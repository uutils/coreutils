// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore dirlink linkx

#![allow(clippy::similar_names)]

use rstest::rstest;
use std::path::{MAIN_SEPARATOR_STR, PathBuf};
#[cfg(all(unix, not(target_os = "android")))]
use std::time::Duration;
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::TestScenario;
use uutests::util_name;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_symlink_existing_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_existing_file";
    let link = "test_symlink_existing_file_link";

    at.touch(file);

    ucmd.args(&["-s", file, link]).succeeds().no_stderr();

    assert!(at.file_exists(file));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);
}

#[test]
#[cfg(windows)]
fn test_symlink_target_with_forward_slashes() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("dir/sub");
    at.write("dir/file", "content");

    scene
        .ucmd()
        .args(&["-s", "dir/file", "link"])
        .succeeds()
        .no_stderr();
    assert_eq!(at.resolve_link("link"), "dir\\file");
    assert_eq!(at.read("link"), "content");

    scene
        .ucmd()
        .args(&["-s", "dir/sub", "dirlink"])
        .succeeds()
        .no_stderr();
    assert_eq!(at.resolve_link("dirlink"), "dir\\sub");
    assert!(at.dir_exists("dirlink"));
}

#[test]
fn test_symlink_dangling_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_dangling_file";
    let link = "test_symlink_dangling_file_link";

    ucmd.args(&["-s", file, link]).succeeds().no_stderr();
    assert!(!at.file_exists(file));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);
}

#[test]
fn test_symlink_existing_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_symlink_existing_dir";
    let link = "test_symlink_existing_dir_link";

    at.mkdir(dir);

    ucmd.args(&["-s", dir, link]).succeeds().no_stderr();
    assert!(at.dir_exists(dir));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), dir);
}

#[test]
fn test_symlink_dangling_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_symlink_dangling_dir";
    let link = "test_symlink_dangling_dir_link";

    ucmd.args(&["-s", dir, link]).succeeds().no_stderr();
    assert!(!at.dir_exists(dir));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), dir);
}

#[test]
fn test_symlink_circular() {
    let (at, mut ucmd) = at_and_ucmd!();
    let link = "test_symlink_circular";

    ucmd.args(&["-s", link]).succeeds().no_stderr();
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), link);
}

#[test]
fn test_symlink_do_not_overwrite() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_do_not_overwrite";
    let link = "test_symlink_do_not_overwrite_link";

    at.touch(file);
    at.touch(link);

    ucmd.args(&["-s", file, link]).fails();
    assert!(at.file_exists(file));
    assert!(at.file_exists(link));
    assert!(!at.is_symlink(link));
}

#[test]
fn test_symlink_overwrite_force() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_symlink_overwrite_force_a";
    let file_b = "test_symlink_overwrite_force_b";
    let link = "test_symlink_overwrite_force_link";

    // Create symlink
    at.symlink_file(file_a, link);
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file_a);

    // Force overwrite of existing symlink
    ucmd.args(&["--force", "-s", file_b, link]).succeeds();
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file_b);
}

/// A forced replace must be atomic, so a concurrent creator always loses.
/// Fails reliably if unlink-then-create ever comes back.
#[uutests::wasi_ignore(RenameNotAtomicReplace)]
#[test]
// Android's app-private filesystem refuses hard links.
#[cfg(all(unix, not(any(target_os = "redox", target_os = "android"))))]
fn test_force_replace_never_leaves_the_destination_name_free() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    for symbolic in [true, false] {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.touch("a");
        at.touch("b");
        if symbolic {
            at.symlink_file("a", "link");
        } else {
            at.hard_link("a", "link");
        }

        let target = at.plus("link");
        let stop = Arc::new(AtomicBool::new(false));
        let claimed = Arc::new(AtomicBool::new(false));

        let (racer_stop, racer_claimed) = (stop.clone(), claimed.clone());
        let racer = std::thread::spawn(move || {
            while !racer_stop.load(Ordering::Relaxed) {
                // Succeeds only if the name is unoccupied at this instant.
                if std::os::unix::fs::symlink("claimed-by-attacker", &target).is_ok() {
                    racer_claimed.store(true, Ordering::Relaxed);
                    return;
                }
            }
        });

        for _ in 0..100 {
            let mut args = vec!["--force"];
            if symbolic {
                args.push("-s");
            }
            args.extend_from_slice(&["b", "link"]);
            scene.ucmd().args(&args).succeeds();
        }

        stop.store(true, Ordering::Relaxed);
        racer.join().unwrap();

        assert!(
            !claimed.load(Ordering::Relaxed),
            "destination name was unoccupied during a forced replace (symbolic={symbolic})"
        );
    }
}

/// Replacing a destination that is already a link to the same inode leaves
/// `rename` with nothing to do, and the temporary must not survive that.
#[test]
// Android's app-private filesystem refuses hard links.
#[cfg(all(unix, not(any(target_os = "redox", target_os = "android"))))]
fn test_force_replace_same_inode_leaves_no_temp_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    at.hard_link("a", "b");

    scene.ucmd().args(&["--force", "a", "b"]).succeeds();

    let leftovers: Vec<_> = std::fs::read_dir(at.as_string())
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|name| name != "a" && name != "b")
        .collect();
    assert!(
        leftovers.is_empty(),
        "forced replace left a temporary behind: {leftovers:?}"
    );
}

/// The destination can sit inside a directory reached through a symlink, as
/// when the target argument is a symlink to a directory. The replace must
/// follow it the same way the first create attempt does.
#[uutests::wasi_ignore(LinkInSymlinkedDirectoryDenied)]
#[test]
#[cfg(unix)]
fn test_force_replace_in_symlinked_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("real");
    at.symlink_dir("real", "dirlink");
    at.symlink_file("old", "real/link");

    ucmd.args(&["-s", "-f", "new", "dirlink/link"]).succeeds();

    assert_eq!(at.resolve_link("real/link"), "new");
}

/// Same as above for a hard link, which goes through the same replace path.
#[uutests::wasi_ignore(LinkInSymlinkedDirectoryDenied)]
#[test]
// Android's app-private filesystem refuses hard links.
#[cfg(all(unix, not(any(target_os = "redox", target_os = "android"))))]
fn test_force_replace_hard_link_in_symlinked_directory() {
    use std::os::unix::fs::MetadataExt;

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("new");
    at.mkdir("real");
    at.symlink_dir("real", "dirlink");
    at.touch("real/link");

    ucmd.args(&["-f", "new", "dirlink/link"]).succeeds();

    assert_eq!(at.metadata("real/link").ino(), at.metadata("new").ino());
}

#[test]
fn test_symlink_overwrite_force_overrides_interactive() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_symlink_overwrite_force_a";
    let file_b = "test_symlink_overwrite_force_b";
    let link = "test_symlink_overwrite_force_link";

    // Create symlink
    at.symlink_file(file_a, link);
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file_a);

    // Force overwrite of existing symlink
    ucmd.args(&["-i", "-f", "-s", file_b, link]).succeeds();
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file_b);
}

#[rstest]
#[case::force(&["-f", "-f"])]
#[case::interactive(&["-i", "-i", "-f"])]
#[case::no_dereference(&["-n", "-n", "-f"])]
#[case::logical(&["-L", "-L", "-f"])]
#[case::physical(&["-P", "-P", "-f"])]
#[case::no_target_directory(&["-T", "-T", "-f"])]
#[case::relative(&["-r", "-r", "-f"])]
#[case::verbose(&["-v", "-v", "-f"])]
#[case::symbolic(&["-s", "-f"])]
fn test_symlink_repeated_option(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("a", "link");
    ucmd.arg("-s")
        .args(args)
        .args(&["b", "link"])
        .succeeds()
        .no_stderr();
    assert_eq!(at.resolve_link("link"), "b");
}

#[rstest]
#[case::backup(&["-b", "-b"], "link~")]
#[case::suffix(&["-b", "-S", "x", "-S", "y"], "linky")]
fn test_symlink_repeated_backup_option(#[case] args: &[&str], #[case] backup: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("a", "link");
    ucmd.arg("-s")
        .args(args)
        .args(&["b", "link"])
        .succeeds()
        .no_stderr();
    assert_eq!(at.resolve_link("link"), "b");
    assert_eq!(at.resolve_link(backup), "a");
    assert!(!at.is_symlink("linkx"));
}

#[rstest]
#[case::different(&["-t", "d1", "-t", "d2"])]
#[case::same(&["-t", "d1", "-t", "d1"])]
fn test_multiple_target_directories(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.mkdir("d1");
    at.mkdir("d2");
    ucmd.args(args)
        .arg("a")
        .fails_with_code(1)
        .stderr_only("ln: multiple target directories specified\n");
    assert!(!at.file_exists("d1/a"));
    assert!(!at.file_exists("d2/a"));
}

#[test]
fn test_symlink_interactive() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file = "test_symlink_interactive_file";
    let link = "test_symlink_interactive_file_link";

    at.touch(file);
    at.touch(link);

    scene
        .ucmd()
        .args(&["-i", "-s", file, link])
        .pipe_in("n")
        .fails()
        .no_stdout();

    assert!(at.file_exists(file));
    assert!(!at.is_symlink(link));

    scene
        .ucmd()
        .args(&["-i", "-s", file, link])
        .pipe_in("Yesh") // spell-checker:disable-line
        .succeeds()
        .no_stdout();

    assert!(at.file_exists(file));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);
}

#[test]
fn test_symlink_interactive_overrides_force() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file = "test_symlink_interactive_file";
    let link = "test_symlink_interactive_file_link";

    at.touch(file);
    at.touch(link);

    scene
        .ucmd()
        .args(&["-f", "-i", "-s", file, link])
        .pipe_in("n")
        .fails()
        .no_stdout();

    assert!(at.file_exists(file));
    assert!(!at.is_symlink(link));

    scene
        .ucmd()
        .args(&["-f", "-i", "-s", file, link])
        .pipe_in("Yesh") // spell-checker:disable-line
        .succeeds()
        .no_stdout();

    assert!(at.file_exists(file));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);
}

#[test]
fn test_symlink_interactive_backup_declined() {
    for (dest, replaced) in [
        ("old", PathBuf::from("old")),
        ("dir", PathBuf::from("dir").join("new")),
    ] {
        let replaced = replaced.to_str().unwrap();
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.mkdir("dir");
        at.write("new", "new");
        at.write("old", "old");
        at.write("dir/new", "old");

        scene
            .ucmd()
            .args(&["-s", "-i", "-b", "new", dest])
            .pipe_in("n")
            .fails()
            .stderr_only(format!("ln: replace '{replaced}'? "));

        assert_eq!(at.read(replaced), "old");
        assert!(!at.file_exists(format!("{replaced}~")));
    }
}

#[test]
fn test_symlink_force_backup_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("file", "content");

    ucmd.args(&["-s", "-f", "-b", "file", "file"]).succeeds();

    assert_eq!(at.resolve_link("file"), "file");
    assert_eq!(at.read("file~"), "content");
}

#[test]
fn test_symlink_simple_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_simple_backup";
    let link = "test_symlink_simple_backup_link";

    at.touch(file);
    at.symlink_file(file, link);
    assert!(at.file_exists(file));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);

    ucmd.args(&["-b", "-s", file, link]).succeeds().no_stderr();

    assert!(at.file_exists(file));

    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);

    let backup = &format!("{link}~");
    assert!(at.is_symlink(backup));
    assert_eq!(at.resolve_link(backup), file);
}

#[test]
fn test_symlink_custom_backup_suffix() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_custom_backup_suffix";
    let link = "test_symlink_custom_backup_suffix_link";
    let suffix = "super-suffix-of-the-century";

    at.touch(file);
    at.symlink_file(file, link);
    assert!(at.file_exists(file));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);

    let arg = &format!("--suffix={suffix}");
    ucmd.args(&["-b", arg, "-s", file, link])
        .succeeds()
        .no_stderr();
    assert!(at.file_exists(file));

    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);

    let backup = &format!("{link}{suffix}");
    assert!(at.is_symlink(backup));
    assert_eq!(at.resolve_link(backup), file);
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_ln_backup_empty_suffix_defaults_to_tilde() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("a", "a\n");
    at.write("b", "b2\n");

    scene
        .ucmd()
        .args(&["-b", "--suffix=", "a", "b"])
        .succeeds()
        .no_stderr();

    assert_eq!(at.read("b"), "a\n");
    assert_eq!(at.read("b~"), "b2\n");
}

#[test]
fn test_symlink_repeated_backup_keeps_last_method() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("b", "b");

    ucmd.args(&["-s", "--backup=numbered", "--backup", "a", "b"])
        .succeeds()
        .no_output();

    assert_eq!(at.resolve_link("b"), "a");
    assert_eq!(at.read("b.~1~"), "b");
}

#[test]
fn test_symlink_suffix_without_backup_option() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("a", "a\n");
    at.write("b", "b2\n");

    assert!(at.file_exists("a"));
    assert!(at.file_exists("b"));
    let suffix = ".sfx";
    let suffix_arg = &format!("--suffix={suffix}");
    scene
        .ucmd()
        .args(&["-s", "-f", suffix_arg, "a", "b"])
        .succeeds()
        .no_stderr();
    assert!(at.file_exists("a"));
    assert!(at.file_exists("b"));
    assert_eq!(at.read("a"), "a\n");
    assert_eq!(at.read("b"), "a\n");
    // we should have created backup for b file
    assert_eq!(at.read(format!("b{suffix}")), "b2\n");
}

#[test]
fn test_symlink_custom_backup_suffix_hyphen_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_custom_backup_suffix";
    let link = "test_symlink_custom_backup_suffix_link";
    let suffix = "-v";

    at.touch(file);
    at.symlink_file(file, link);
    assert!(at.file_exists(file));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);

    let arg = &format!("--suffix={suffix}");
    ucmd.args(&["-b", arg, "-s", file, link])
        .succeeds()
        .no_stderr();
    assert!(at.file_exists(file));

    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);

    let backup = &format!("{link}{suffix}");
    assert!(at.is_symlink(backup));
    assert_eq!(at.resolve_link(backup), file);
}

#[test]
fn test_symlink_backup_numbering() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_backup_numbering";
    let link = "test_symlink_backup_numbering_link";

    at.touch(file);
    at.symlink_file(file, link);
    assert!(at.file_exists(file));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);

    ucmd.args(&["-s", "--backup=t", file, link])
        .succeeds()
        .no_stderr();
    assert!(at.file_exists(file));

    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);

    let backup = &format!("{link}.~1~");
    assert!(at.is_symlink(backup));
    assert_eq!(at.resolve_link(backup), file);
}

#[test]
fn test_symlink_existing_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_existing_backup";
    let link = "test_symlink_existing_backup_link";
    let link_backup = "test_symlink_existing_backup_link.~1~";
    let resulting_backup = "test_symlink_existing_backup_link.~2~";

    // Create symlink and verify
    at.touch(file);
    at.symlink_file(file, link);
    assert!(at.file_exists(file));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file);

    // Create backup symlink and verify
    at.symlink_file(file, link_backup);
    assert!(at.file_exists(file));
    assert!(at.is_symlink(link_backup));
    assert_eq!(at.resolve_link(link_backup), file);

    ucmd.args(&["-s", "--backup=nil", file, link])
        .succeeds()
        .no_stderr();
    assert!(at.file_exists(file));

    assert!(at.is_symlink(link_backup));
    assert_eq!(at.resolve_link(link_backup), file);

    assert!(at.is_symlink(resulting_backup));
    assert_eq!(at.resolve_link(resulting_backup), file);
}

#[test]
fn test_symlink_target_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_ln_target_dir_dir";
    let file_a = "test_ln_target_dir_file_a";
    let file_b = "test_ln_target_dir_file_b";

    at.touch(file_a);
    at.touch(file_b);
    at.mkdir(dir);

    ucmd.args(&["-s", "-t", dir, file_a, file_b])
        .succeeds()
        .no_stderr();

    let file_a_link = &format!("{dir}/{file_a}");
    assert!(at.is_symlink(file_a_link));
    assert_eq!(at.resolve_link(file_a_link), file_a);

    let file_b_link = &format!("{dir}/{file_b}");
    assert!(at.is_symlink(file_b_link));
    assert_eq!(at.resolve_link(file_b_link), file_b);
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_symlink_target_dir_non_utf8_source_name() {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let target_dir = "test_symlink_target_dir_non_utf8";
    let source_bytes = b"source_\xFF\xFE";
    let source_name = OsStr::from_bytes(source_bytes);

    at.mkdir(target_dir);
    at.touch(source_name);

    scene
        .ucmd()
        .args(&["-s", "-t", target_dir])
        .arg(source_name)
        .succeeds()
        .no_stderr();

    let target_dir_path = at.plus(target_dir);
    let mut dir_entries = fs::read_dir(&target_dir_path)
        .expect("reading target directory entries after creating symlink");
    let created_entry = dir_entries
        .next()
        .expect("finding created entry in target directory")
        .expect("reading created target-directory entry");
    assert!(
        dir_entries.next().is_none(),
        "expected only one created entry in target directory"
    );
    assert_eq!(
        created_entry.file_name().as_os_str().as_bytes(),
        source_bytes
    );

    let created_link_path = target_dir_path.join(source_name);
    let created_link_target = fs::read_link(&created_link_path)
        .expect("reading created symlink target in target directory");
    assert_eq!(created_link_target.as_os_str().as_bytes(), source_bytes);
}

#[test]
fn test_symlink_target_dir_from_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_ln_target_dir_dir";
    let from_dir = "test_ln_target_dir_from_dir";
    let filename_a = "test_ln_target_dir_file_a";
    let filename_b = "test_ln_target_dir_file_b";
    let file_a = &format!("{from_dir}/{filename_a}");
    let file_b = &format!("{from_dir}/{filename_b}");

    at.mkdir(from_dir);
    at.touch(file_a);
    at.touch(file_b);
    at.mkdir(dir);

    ucmd.args(&["-s", "-t", dir, file_a, file_b])
        .succeeds()
        .no_stderr();

    let file_a_link = &format!("{dir}/{filename_a}");
    assert!(at.is_symlink(file_a_link));
    assert_eq!(
        at.resolve_link(file_a_link),
        file_a.replace('/', MAIN_SEPARATOR_STR)
    );

    let file_b_link = &format!("{dir}/{filename_b}");
    assert!(at.is_symlink(file_b_link));
    assert_eq!(
        at.resolve_link(file_b_link),
        file_b.replace('/', MAIN_SEPARATOR_STR)
    );
}

#[test]
fn test_symlink_overwrite_dir_fail() {
    let (at, mut ucmd) = at_and_ucmd!();
    let path_a = "test_symlink_overwrite_dir_a";
    let path_b = "test_symlink_overwrite_dir_b";

    at.touch(path_a);
    at.mkdir(path_b);

    assert!(
        !ucmd
            .args(&["-s", "-T", path_a, path_b])
            .fails()
            .stderr_str()
            .is_empty()
    );
}

#[test]
fn test_symlink_errors() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_symlink_errors_dir";
    let file_a = "test_symlink_errors_file_a";
    let file_b = "test_symlink_errors_file_b";

    at.mkdir(dir);
    at.touch(file_a);
    at.touch(file_b);

    // $ ln -T -t a b
    // ln: cannot combine --target-directory (-t) and --no-target-directory (-T)
    ucmd.args(&["-T", "-t", dir, file_a, file_b]).fails();
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_hard_link_verbose() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file_a = "test_hard_link_verbose_file_a";
    let file_b = "test_hard_link_verbose_file_b";

    at.touch(file_a);

    scene
        .ucmd()
        .args(&["-v", file_a, file_b])
        .succeeds()
        .stdout_only(format!("'{file_b}' => '{file_a}'\n"));

    scene
        .ucmd()
        .args(&["-v", "--backup=numbered", file_a, file_b])
        .succeeds()
        .stdout_only(format!("'{file_b}.~1~' ~ '{file_b}' => '{file_a}'\n"));
}

#[test]
fn test_symlink_verbose() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file_a = "test_symlink_verbose_file_a";
    let file_b = "test_symlink_verbose_file_b";

    at.touch(file_a);

    scene
        .ucmd()
        .args(&["-s", "-v", file_a, file_b])
        .succeeds()
        .stdout_only(format!("'{file_b}' -> '{file_a}'\n"));

    at.touch(file_b);

    scene
        .ucmd()
        .args(&["-s", "-v", "-b", file_a, file_b])
        .succeeds()
        .stdout_only(format!("'{file_b}~' ~ '{file_b}' -> '{file_a}'\n"));
}

#[test]
fn test_symlink_target_only() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_symlink_target_only";

    at.mkdir(dir);

    assert!(
        !ucmd
            .args(&["-s", "-t", dir])
            .fails()
            .stderr_str()
            .is_empty()
    );
}

#[test]
fn test_symlink_implicit_target_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_symlink_implicit_target_dir";
    // On windows, slashes aren't allowed in symlink targets, so use
    // PathBuf to construct `file` instead of simple "dir/file".
    let filename = "test_symlink_implicit_target_file";
    let path = PathBuf::from(dir).join(filename);
    let file = &path.to_string_lossy();

    at.mkdir(dir);
    at.touch(&path);

    ucmd.args(&["-s", file]).succeeds().no_stderr();

    assert!(at.file_exists(filename));
    assert!(at.is_symlink(filename));
    assert_eq!(at.resolve_link(filename), *file);
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_symlink_to_dir_2args() {
    let (at, mut ucmd) = at_and_ucmd!();
    let filename = "test_symlink_to_dir_2args_file";
    let from_file = &format!("{}/{filename}", at.as_string());
    let to_dir = "test_symlink_to_dir_2args_to_dir";
    let to_file = &format!("{to_dir}/{filename}");

    at.mkdir(to_dir);
    at.touch(from_file);

    ucmd.args(&["-s", from_file, to_dir]).succeeds().no_stderr();

    assert!(at.file_exists(to_file));
    assert!(at.is_symlink(to_file));
    assert_eq!(at.resolve_link(to_file), filename);
}

#[test]
fn test_symlink_missing_destination() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_missing_destination";

    at.touch(file);

    ucmd.args(&["-s", "-T", file]).fails().stderr_is(format!(
        "ln: missing destination file operand after '{file}'\n"
    ));
}

#[test]
fn test_symlink_error_includes_destination() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_symlink_error_includes_destination";
    let link = "no_such_dir/test_symlink_error_includes_destination";

    at.touch(file);

    ucmd.args(&["-s", file, link]).fails().stderr_is(format!(
        "ln: failed to create symbolic link '{link}': No such file or directory\n"
    ));
}

#[test]
fn test_symlink_relative() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_symlink_relative_a";
    let link = "test_symlink_relative_link";

    at.touch(file_a);

    // relative symlink
    ucmd.args(&["-r", "-s", file_a, link]).succeeds();
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file_a);
}

#[test]
fn test_symlink_relative_path() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_symlink_existing_dir";
    let file_a = "test_symlink_relative_a";
    let link = "test_symlink_relative_link";
    let multi_dir =
        "test_symlink_existing_dir/../test_symlink_existing_dir/../test_symlink_existing_dir/../";
    let p = PathBuf::from(multi_dir).join(file_a);
    at.mkdir(dir);

    // relative symlink
    // Thanks to -r, all the ../ should be resolved to a single file
    ucmd.args(&["-r", "-s", "-v", &p.to_string_lossy(), link])
        .succeeds()
        .stdout_only(format!("'{link}' -> '{file_a}'\n"));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file_a);

    // Run the same command without -r to verify that we keep the full
    // crazy path
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-s", "-v", &p.to_string_lossy(), link])
        .succeeds()
        .stdout_only(format!("'{link}' -> '{}'\n", p.to_string_lossy()));
    assert!(at.is_symlink(link));
    assert_eq!(
        at.resolve_link(link),
        p.to_string_lossy().replace('/', MAIN_SEPARATOR_STR)
    );
}

#[test]
fn test_symlink_relative_dir() {
    let (at, mut ucmd) = at_and_ucmd!();

    let dir = "test_symlink_existing_dir";
    let link = "test_symlink_existing_dir_link";

    at.mkdir(dir);

    ucmd.args(&["-s", "-r", dir, link]).succeeds().no_stderr();
    assert!(at.dir_exists(dir));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), dir);
}

#[test]
fn test_symlink_no_deref_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let dir1 = "foo";
    let dir2 = "bar";
    let link = "baz";

    at.mkdir(dir1);
    at.mkdir(dir2);
    scene
        .ucmd()
        .args(&["-s", dir2, link])
        .succeeds()
        .no_stderr();
    assert!(at.dir_exists(dir1));
    assert!(at.dir_exists(dir2));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), dir2);

    // try the normal behavior
    scene
        .ucmd()
        .args(&["-sf", dir1, link])
        .succeeds()
        .no_stderr();
    assert!(at.dir_exists(dir1));
    assert!(at.dir_exists(dir2));
    assert!(at.is_symlink("baz/foo"));
    assert_eq!(at.resolve_link("baz/foo"), dir1);

    // Doesn't work without the force
    scene.ucmd().args(&["-sn", dir1, link]).fails();

    // Try with the no-deref
    scene
        .ucmd()
        .args(&["-sfn", dir1, link])
        .succeeds()
        .no_stderr();
    assert!(at.dir_exists(dir1));
    assert!(at.dir_exists(dir2));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), dir1);
}

#[test]
fn test_symlink_no_deref_file_in_destination_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file1 = "foo";
    let file2 = "bar";

    let dest = "baz";

    let link1 = "baz/foo";
    let link2 = "baz/bar";

    at.touch(file1);
    at.touch(file2);
    at.mkdir(dest);

    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
    assert!(at.dir_exists(dest));

    // -n and -f should work alone
    scene
        .ucmd()
        .args(&["-sn", file1, dest])
        .succeeds()
        .no_stderr();
    assert!(at.is_symlink(link1));
    assert_eq!(at.resolve_link(link1), file1);

    scene
        .ucmd()
        .args(&["-sf", file1, dest])
        .succeeds()
        .no_stderr();
    assert!(at.is_symlink(link1));
    assert_eq!(at.resolve_link(link1), file1);

    // -n alone should fail if destination exists already (it should now)
    scene.ucmd().args(&["-sn", file1, dest]).fails();

    // -nf should also work
    scene
        .ucmd()
        .args(&["-snf", file1, dest])
        .succeeds()
        .no_stderr();
    assert!(at.is_symlink(link1));
    assert_eq!(at.resolve_link(link1), file1);

    scene
        .ucmd()
        .args(&["-snf", file1, file2, dest])
        .succeeds()
        .no_stderr();
    assert!(at.is_symlink(link1));
    assert_eq!(at.resolve_link(link1), file1);
    assert!(at.is_symlink(link2));
    assert_eq!(at.resolve_link(link2), file2);
}

#[test]
fn test_symlink_no_deref_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file1 = "foo";
    let file2 = "bar";
    let link = "baz";

    at.touch(file1);
    at.touch(file2);
    scene
        .ucmd()
        .args(&["-s", file2, link])
        .succeeds()
        .no_stderr();
    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file2);

    // try the normal behavior
    scene
        .ucmd()
        .args(&["-sf", file1, link])
        .succeeds()
        .no_stderr();
    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
    assert!(at.is_symlink("baz"));
    assert_eq!(at.resolve_link("baz"), file1);

    // Doesn't work without the force
    scene.ucmd().args(&["-sn", file1, link]).fails();

    // Try with the no-deref
    scene.ucmd().args(&["-sfn", file1, link]).succeeds();
    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
    assert!(at.is_symlink(link));
    assert_eq!(at.resolve_link(link), file1);
}

#[test]
fn test_relative_requires_symbolic() {
    new_ucmd!().args(&["-r", "foo", "bar"]).fails();
}

#[test]
fn test_relative_target_with_no_parent() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("src", "data");
    ucmd.args(&["-rsfT", "src", ""]).fails_with_code(1);
}

#[test]
fn test_relative_dst_already_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file1");
    at.symlink_file("file1", "file2");
    ucmd.arg("-srf").arg("file1").arg("file2").succeeds();
    at.is_symlink("file2");
}

#[uutests::wasi_ignore(ReadLinkAbsoluteFailsViaHarness)]
#[test]
fn test_relative_src_already_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file1");
    at.symlink_file("file1", "file2");
    ucmd.arg("-sr").arg("file2").arg("file3").succeeds();
    assert!(at.resolve_link("file3").ends_with("file1"));
}

#[test]
fn test_relative_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.args(&["-sr", "dir", "dir/recursive"]).succeeds();
    assert_eq!(at.resolve_link("dir/recursive"), ".");
}

#[test]
fn test_backup_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file1");
    ucmd.args(&["--backup", "file1", "./file1"])
        .fails()
        .stderr_contains("n: 'file1' and './file1' are the same file");
}

#[test]
fn test_backup_simple_numbered_same_file() {
    for backup in ["--backup=simple", "--backup=numbered"] {
        for args in [
            vec![backup, "a", "a"],
            vec!["-f", backup, "a", "a"],
            vec!["-f", backup, "./a", "a"],
        ] {
            let (at, mut ucmd) = at_and_ucmd!();
            at.write("a", "content");

            ucmd.args(&args)
                .fails_with_code(1)
                .stderr_contains("are the same file");

            assert_eq!(at.read("a"), "content");
            assert!(!at.file_exists("a~"));
            assert!(!at.file_exists("a.~1~"));
        }
    }
}

#[test]
fn test_backup_force_interactive_refuse_directory() {
    for args in [
        vec!["-s", "-b", "-t", "site", "src/static"],
        vec!["-s", "--backup=numbered", "-t", "site", "src/static"],
        vec!["-s", "-S", ".bak", "-t", "site", "src/static"],
        vec!["-s", "-f", "-b", "-t", "site", "src/static"],
        vec!["-s", "-r", "-b", "-t", "site", "src/static"],
        vec!["-s", "-f", "-t", "site", "src/static"],
        vec!["-s", "-i", "-t", "site", "src/static"],
        vec!["-s", "-b", "-T", "src/static", "site/static"],
        vec!["-b", "-t", "site", "static"],
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir_all("site/static");
        at.write("site/static/app.js", "original");
        at.mkdir_all("src/static");
        at.touch("static");

        // ln refuses before reading the answer, so it may exit before the
        // input is written.
        ucmd.args(&args)
            .pipe_in("y\n")
            .ignore_stdin_write_error()
            .fails_with_code(1)
            .stderr_contains("static: cannot overwrite directory");

        assert!(at.dir_exists("site/static"));
        assert_eq!(at.read("site/static/app.js"), "original");
        assert!(!at.dir_exists("site/static~"));
        assert!(!at.dir_exists("site/static.~1~"));
        assert!(!at.dir_exists("site/static.bak"));
    }
}

#[test]
fn test_backup_symlink_to_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("site");
    at.mkdir_all("src/static");
    at.mkdir("other");
    at.relative_symlink_dir("../other", "site/static");

    ucmd.args(&["-s", "-b", "-t", "site", "src/static"])
        .succeeds()
        .no_stderr();

    assert_eq!(
        at.read_symlink("site/static"),
        "src/static".replace('/', MAIN_SEPARATOR_STR)
    );
    assert_eq!(
        at.read_symlink("site/static~"),
        "../other".replace('/', MAIN_SEPARATOR_STR)
    );
}

#[test]
fn test_backup_simple_same_file_into_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d");
    at.write("d/a", "content");

    ucmd.args(&["-f", "--backup=simple", "d/a", "d"])
        .fails_with_code(1)
        .stderr_contains("are the same file");

    assert_eq!(at.read("d/a"), "content");
    assert!(!at.file_exists("d/a~"));
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_backup_existing_hard_linked_under_different_name() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.hard_link("a", "b");

    ucmd.args(&["--backup", "a", "b"]).succeeds().no_stderr();

    assert!(at.file_exists("a"));
    assert!(at.file_exists("b"));
    assert!(at.file_exists("b~"));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_backup_existing_hard_linked_target_is_fifo() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.hard_link("a", "b");
    at.mkfifo("b~");

    ucmd.args(&["--backup", "a", "b"])
        .timeout(Duration::from_secs(10))
        .succeeds()
        .no_stderr();

    assert!(at.file_exists("a"));
    assert!(at.file_exists("b"));
    assert!(!at.is_fifo("b~"));
}

#[test]
fn test_backup_force() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("a", "a\n");
    at.write("b", "b2\n");

    scene.ucmd().args(&["-s", "b", "b~"]).succeeds().no_stderr();
    assert!(at.file_exists("a"));
    assert!(at.file_exists("b"));
    assert!(at.file_exists("b~"));
    scene
        .ucmd()
        .args(&["-s", "-f", "--b=simple", "a", "b"])
        .succeeds()
        .no_stderr();
    assert!(at.file_exists("a"));
    assert!(at.file_exists("b"));
    assert!(at.file_exists("b~"));
    assert_eq!(at.read("a"), "a\n");
    assert_eq!(at.read("b"), "a\n");
    // we should have the same content as b as we had time to do a backup
    assert_eq!(at.read("b~"), "b2\n");
}

#[test]
fn test_hard_logical() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "file1";
    let link = "symlink1";
    let target = "hard-to-a";
    let target2 = "hard-to-a2";
    at.touch(file_a);
    at.symlink_file(file_a, link);

    ucmd.args(&["-P", "-L", link, target]);
    assert!(!at.is_symlink(target));

    ucmd.args(&["-P", "-L", "-s", link, target2]);
    assert!(!at.is_symlink(target2));
}

#[test]
fn test_hard_logical_non_exit_fail() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_a = "/no-such-dir";
    let link = "hard-to-dangle";

    at.relative_symlink_dir(file_a, "no-such-dir");

    scene
        .ucmd()
        .args(&["-L", "no-such-dir", link])
        .fails()
        .stderr_contains("failed to access 'no-such-dir'");
}

#[test]
fn test_hard_logical_dir_fail() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "d";
    at.mkdir(dir);
    let target = "link-to-dir";

    scene.ucmd().args(&["-s", dir, target]).succeeds();

    scene
        .ucmd()
        .args(&["-L", target, "hard-to-dir-link"])
        .fails()
        .stderr_contains("hard link not allowed for directory");
}

#[test]
fn test_symlink_remove_existing_same_src_and_dest() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.write("a", "sample");
    ucmd.args(&["-sf", "a", "a"])
        .fails_with_code(1)
        .stderr_contains("'a' and 'a' are the same file");
    assert!(at.file_exists("a") && !at.symlink_exists("a"));
    assert_eq!(at.read("a"), "sample");
}

#[test]
fn test_force_same_file_detected_after_canonicalization() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.write("file", "hello");

    ucmd.args(&["-f", "file", "./file"])
        .fails_with_code(1)
        .stderr_contains("are the same file");

    assert!(at.file_exists("file"));
    assert_eq!(at.read("file"), "hello");
}

#[rstest]
#[case::force(&["-f", "link", "link"])]
#[case::force_dot(&["-f", "link", "./link"])]
#[case::force_target_dir(&["-f", "-t", ".", "link"])]
#[case::force_no_target_dir(&["-fT", "link", "link"])]
#[case::force_physical(&["-fP", "link", "link"])]
#[case::dangling(&["-f", "dangling", "dangling"])]
#[cfg(unix)]
fn test_force_hard_link_symlink_onto_itself(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("file", "hello");
    at.symlink_file("file", "link");
    at.symlink_file("missing", "dangling");

    ucmd.args(args)
        .fails_with_code(1)
        .stderr_contains("are the same file");

    assert_eq!(at.resolve_link("link"), "file");
    assert_eq!(at.resolve_link("dangling"), "missing");
}

#[rstest]
#[case::backup(&["-b", "file", "link"])]
#[case::backup_force(&["-bf", "file", "link"])]
#[cfg(all(unix, not(target_os = "android")))]
fn test_backup_symlink_to_source_is_replaced(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("file", "hello");
    at.symlink_file("file", "link");

    ucmd.args(args).succeeds().no_stderr();

    assert!(!at.is_symlink("link"));
    assert_eq!(at.read("link"), "hello");
    assert_eq!(at.resolve_link("link~"), "file");
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_force_ln_existing_hard_link_entry() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("file", "hardlink\n");
    at.mkdir("dir");

    scene.ucmd().args(&["file", "dir"]).succeeds().no_stderr();
    assert!(at.file_exists("dir/file"));

    scene
        .ucmd()
        .args(&["-f", "file", "dir"])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists("file"));
    assert!(at.file_exists("dir/file"));
    assert_eq!(at.read("file"), "hardlink\n");
    assert_eq!(at.read("dir/file"), "hardlink\n");

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let source_inode = at.metadata("file").ino();
        let target_inode = at.metadata("dir/file").ino();
        assert_eq!(source_inode, target_inode);
    }
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_ln_seen_file() {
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
    // b/f still exists
    assert!(at.plus("b").join("f").exists());
    // a/f still exists
    assert!(at.plus("a").join("f").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Check inode numbers
        let inode_a_f = at.plus("a").join("f").metadata().unwrap().ino();
        let inode_b_f = at.plus("b").join("f").metadata().unwrap().ino();
        let inode_c_f = at.plus("c").join("f").metadata().unwrap().ino();

        assert_eq!(
            inode_a_f, inode_c_f,
            "Inode numbers of a/f and c/f should be equal"
        );
        assert_ne!(
            inode_b_f, inode_c_f,
            "Inode numbers of b/f and c/f should not be equal"
        );
    }
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_ln_non_utf8_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a test file with non-UTF-8 bytes in the name
    let non_utf8_bytes = b"test_\xFF\xFE.txt";
    let non_utf8_name = OsStr::from_bytes(non_utf8_bytes);
    let non_utf8_link_bytes = b"link_\xFF\xFE.txt";
    let non_utf8_link_name = OsStr::from_bytes(non_utf8_link_bytes);

    // Create the actual file
    at.touch(non_utf8_name);

    // Test creating a hard link with non-UTF-8 file names
    scene
        .ucmd()
        .arg(non_utf8_name)
        .arg(non_utf8_link_name)
        .succeeds();

    // Both files should exist
    assert!(at.file_exists(non_utf8_name));
    assert!(at.file_exists(non_utf8_link_name));

    // Test creating a symbolic link with non-UTF-8 file names
    let symlink_bytes = b"symlink_\xFF\xFE.txt";
    let symlink_name = OsStr::from_bytes(symlink_bytes);

    scene
        .ucmd()
        .args(&["-s"])
        .arg(non_utf8_name)
        .arg(symlink_name)
        .succeeds();

    // Check if symlink was created successfully
    let symlink_path = at.plus(symlink_name);
    assert!(symlink_path.is_symlink());
}

#[test]
fn test_ln_hard_link_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("dir");

    scene
        .ucmd()
        .args(&["dir", "dir_link"])
        .fails()
        .stderr_contains("hard link not allowed for directory");
}

#[test]
fn test_ln_backup_no_path_traversal() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("a");
    at.touch("b");
    at.mkdir("b_");

    scene
        .ucmd()
        .args(&["-S", "_/../c", "-s", "a", "b"])
        .succeeds();

    assert!(!at.file_exists("c"));
    assert!(at.plus("b").is_symlink());
    assert!(at.file_exists("b~"));
    assert!(!at.plus("b~").is_symlink());
}

#[test]
fn test_ln_no_dereference_symbolic() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("a");
    at.symlink_dir("a", "b");
    at.touch("x");
    scene
        .ucmd()
        .args(&["-n", "x", "b"])
        .fails()
        .stderr_contains("failed to create hard link 'b'")
        // strerror(EEXIST), as GNU prints it
        .stderr_contains("File exists");
    assert!(!at.file_exists("a/x"));
    #[cfg(not(target_os = "android"))]
    {
        scene.ucmd().args(&["-bn", "x", "b"]).succeeds();
        assert!(!at.file_exists("a/x"));
        assert!(at.file_exists("b"));
        assert!(at.is_symlink("b~"));
    }
}

#[test]
fn test_ln_backup_nonexistent_rollback() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("dst");

    scene
        .ucmd()
        .args(&["--backup", "/non/existent/path", "dst"])
        .fails();

    assert!(!at.file_exists("dst~"));
    assert!(at.file_exists("dst"));
}

#[test]
fn test_hard_link_force_failed_link_keeps_destination() {
    // Regression for #14550: a failed forced link must not delete the destination.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("dst", "keep\n");

    ucmd.args(&["-f", "no_such_source", "dst"]).fails();

    assert!(at.file_exists("dst"));
    assert_eq!(at.read("dst"), "keep\n");
}

#[test]
fn test_hard_link_inaccessible_source() {
    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.args(&["missing", "link"])
        .fails_with_code(1)
        .stderr_only("ln: failed to access 'missing': No such file or directory\n");
    assert!(!at.file_exists("link"));
}

#[test]
fn test_hard_link_force_inaccessible_source_keeps_destination() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("link", "keep\n");

    ucmd.args(&["-f", "missing", "link"])
        .fails_with_code(1)
        .stderr_only("ln: failed to access 'missing': No such file or directory\n");
    assert_eq!(at.read("link"), "keep\n");
}

#[test]
#[cfg(not(windows))]
fn test_hard_link_source_with_trailing_slash() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");

    ucmd.args(&["f/", "link"])
        .fails_with_code(1)
        .stderr_only("ln: failed to access 'f/': Not a directory\n");
    assert!(!at.file_exists("link"));
}

#[test]
#[cfg(unix)]
fn test_hard_link_source_permission_denied() {
    use rustix::process::geteuid;
    use std::os::unix::fs::PermissionsExt;

    // root can still look inside a mode 0 directory
    if geteuid().is_root() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("dir/x");
    std::fs::set_permissions(at.plus("dir"), PermissionsExt::from_mode(0o000)).unwrap();

    let result = ucmd.args(&["dir/x", "link"]).run();

    std::fs::set_permissions(at.plus("dir"), PermissionsExt::from_mode(0o755)).unwrap();
    result
        .failure()
        .code_is(1)
        .stderr_only("ln: failed to access 'dir/x': Permission denied\n");
    assert!(!at.file_exists("link"));
}

#[rstest]
#[case::short_backup(&["-b", "missing", "report"])]
#[case::simple_backup(&["--backup=simple", "missing", "report"])]
#[case::numbered_backup(&["--backup=numbered", "missing", "report"])]
#[case::force_backup(&["-f", "-b", "missing", "report"])]
#[case::interactive_backup(&["-i", "-b", "missing", "report"])]
fn test_backup_missing_source_preserves_existing_backup(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("report", "current\n");
    at.write("report~", "previous\n");

    ucmd.args(args)
        .fails_with_code(1)
        .stderr_only("ln: failed to access 'missing': No such file or directory\n");

    assert_eq!(at.read("report"), "current\n");
    assert_eq!(at.read("report~"), "previous\n");
    assert!(!at.file_exists("report.~1~"));
}

#[test]
fn test_backup_directory_source_preserves_existing_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("source_dir");
    at.write("report", "current\n");
    at.write("report~", "previous\n");

    ucmd.args(&["-b", "source_dir", "report"])
        .fails_with_code(1)
        .stderr_only("ln: source_dir: hard link not allowed for directory\n");

    assert_eq!(at.read("report"), "current\n");
    assert_eq!(at.read("report~"), "previous\n");
}

#[test]
fn test_backup_missing_source_symlink_still_replaces_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("report", "current\n");
    at.write("report~", "previous\n");

    ucmd.args(&["-s", "-b", "missing", "report"])
        .succeeds()
        .no_stderr();

    assert!(at.is_symlink("report"));
    assert_eq!(at.resolve_link("report"), "missing");
    assert_eq!(at.read("report~"), "current\n");
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_backup_multiple_sources_missing_preserves_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.write("good", "new\n");
    at.write("dir/missing", "current\n");
    at.write("dir/missing~", "previous\n");
    at.write("dir/good", "old\n");

    ucmd.args(&["-b", "missing", "good", "dir"])
        .fails_with_code(1)
        .stderr_only("ln: failed to access 'missing': No such file or directory\n");

    assert_eq!(at.read("dir/missing"), "current\n");
    assert_eq!(at.read("dir/missing~"), "previous\n");
    assert_eq!(at.read("dir/good"), "new\n");
    assert_eq!(at.read("dir/good~"), "old\n");
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_backup_dangling_symlink_source_physical_vs_logical() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.relative_symlink_file("no_such_target", "dangle");
    at.write("report", "current\n");
    at.write("report~", "previous\n");

    scene
        .ucmd()
        .args(&["-L", "-b", "dangle", "report"])
        .fails_with_code(1)
        .stderr_only("ln: failed to access 'dangle': No such file or directory\n");

    assert_eq!(at.read("report"), "current\n");
    assert_eq!(at.read("report~"), "previous\n");

    scene
        .ucmd()
        .args(&["-b", "dangle", "report"])
        .succeeds()
        .no_stderr();

    assert!(at.is_symlink("report"));
    assert_eq!(at.resolve_link("report"), "no_such_target");
    assert_eq!(at.read("report~"), "current\n");
}

/// `ln -f` must not fail with "File exists" when the destination is
/// created concurrently by another process: it retries through a
/// temporary name, like GNU. The retry replaces the destination
/// atomically, which only the unix rename-over path provides, so this
/// hammer test is unix-only.
#[test]
#[cfg(unix)]
fn test_ln_force_concurrent_destination() {
    use std::thread;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");

    let src = at.plus("file").to_string_lossy().to_string();
    let dst = at.plus("link").to_string_lossy().to_string();
    let bin_path = scene.bin_path.clone();

    let mut handles = vec![];
    for _ in 0..8 {
        let (src, dst) = (src.clone(), dst.clone());
        let bin_path = bin_path.clone();
        handles.push(thread::spawn(move || {
            for _ in 0..50 {
                let out = std::process::Command::new(&bin_path)
                    .args(["ln", "-sf", &src, &dst])
                    .output()
                    .expect("failed to spawn ln");
                assert!(
                    out.status.success(),
                    "ln failed: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }

    assert_eq!(at.resolve_link("link"), "file");
}

/// A destination that does not resolve, like a regular file named with
/// a trailing slash, must keep failing with "File exists" instead of
/// being replaced through the atomic fallback: `Path::file_name` would
/// strip the slash and rename over the file.
#[test]
#[cfg(unix)]
fn test_ln_force_destination_does_not_resolve() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("target", "target");
    at.write("notes", "data");

    let mut ucmd = scene.ucmd();
    ucmd.args(&["-sf", "target", "notes/"])
        .fails()
        .stderr_contains("File exists");
    assert_eq!(at.read("notes"), "data");
    assert!(!at.is_symlink("notes"));

    // No backup is made either, since the destination does not resolve.
    let mut ucmd = scene.ucmd();
    ucmd.args(&["-sfb", "target", "notes/"])
        .fails()
        .stderr_contains("File exists");
    assert!(!at.plus("notes~").exists());
    assert_eq!(at.read("notes"), "data");
}
