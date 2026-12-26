// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (words) READMECAREFULLY birthtime doesntexist oneline onetwo somebackup lrwx somefile somegroup somehiddenbackup somehiddenfile tabsize aaaaaaaa bbbb cccc dddddddd ncccc neee naaaaa nbcdef nfffff dired subdired tmpfs mdir COLORTERM mexe bcdef mfoo timefile
// spell-checker:ignore (words) fakeroot setcap drwxr bcdlps mdangling mentry awith acolons NOFILE NOTCAPABLE iproduct newfstatat isox

#![allow(
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::cast_possible_truncation
)]

use regex::Regex;
#[cfg(unix)]
use rlimit::Resource;
#[cfg(target_os = "linux")]
use std::ffi::OsStr;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStrExt;
#[cfg(all(unix, not(target_os = "openbsd")))]
use std::os::unix::fs::MetadataExt;
#[cfg(not(windows))]
use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;
use std::{path::Path, time::SystemTime};
#[cfg(not(target_os = "openbsd"))]
use uucore::format::human::{SizeFormat, human_readable};
use uutests::new_ucmd;
#[cfg(unix)]
use uutests::unwrap_or_return;
use uutests::util::TestScenario;
#[cfg(any(unix, feature = "selinux"))]
use uutests::util::expected_result;
use uutests::{at_and_ucmd, path, util_name};

const LONG_ARGS: &[&str] = &[
    "-l",
    "--long",
    "--format=long",
    "--format=lon",
    "--for=long",
    "--format=verbose",
    "--for=verbose",
];

const ACROSS_ARGS: &[&str] = &[
    "-x",
    "--format=across",
    "--format=acr",
    "--format=horizontal",
    "--for=across",
    "--for=horizontal",
];

const COMMA_ARGS: &[&str] = &["-m", "--format=commas", "--for=commas"];

const COLUMN_ARGS: &[&str] = &["-C", "--format=columns", "--for=columns"];

#[test]
#[cfg(unix)]
fn test_directory_in_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");

    scene
        .ucmd()
        .arg("file/missing")
        .fails_with_code(2)
        .stderr_is("ls: cannot access 'file/missing': Not a directory\n");
}

#[test]
fn test_name_too_long() {
    let name = "a".repeat(300);
    let result = new_ucmd!().arg(&name).fails_with_code(2);
    #[cfg(all(unix, not(target_env = "musl"), not(wasi_runner)))]
    result.stderr_is(format!("ls: cannot access '{name}': File name too long\n"));
    // musl and wasi-libc spell strerror(ENAMETOOLONG) "Filename too long", unlike glibc's
    // "File name too long".
    #[cfg(any(not(unix), target_env = "musl", wasi_runner))]
    result
        .stderr_contains(format!("ls: cannot access '{name}': "))
        .stderr_does_not_contain("os error");
}

#[test]
#[cfg(windows)]
fn test_invalid_filename_windows() {
    // `*` and `<` cannot appear in a Windows file name, so the lookup fails
    // with ERROR_INVALID_NAME rather than "not found"
    for name in ["a*", "a<b"] {
        new_ucmd!()
            .arg(name)
            .fails_with_code(2)
            .stderr_contains(format!("ls: cannot access '{name}': "))
            .stderr_does_not_contain("unknown io error")
            .stderr_does_not_contain("os error");
    }
}

#[test]
fn test_invalid_flag() {
    new_ucmd!()
        .arg("--invalid-argument")
        .fails_with_code(2)
        .no_stdout();
}

#[rstest::rstest]
#[case::missing_value(
    "-w",
    2,
    "option '-w' requires an argument",
    "option requires an argument -- 'w'"
)]
#[case::empty_choice(
    "--sort=",
    1,
    "invalid value '' for '--sort'",
    "ambiguous argument '' for '--sort'"
)]
fn test_missing_option_value(
    #[case] arg: &str,
    #[case] code: i32,
    #[case] message: &str,
    #[case] plain: &str,
) {
    new_ucmd!()
        .env("LC_ALL", "C")
        .arg(arg)
        .fails_with_code(code)
        .no_stdout()
        .stderr_contains(plain)
        .stderr_contains("Try 'ls --help' for more information.");
    new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .arg(arg)
        .fails_with_code(code)
        .no_stdout()
        .stderr_contains(message);
}

#[test]
fn test_invalid_value_returns_1() {
    // Invalid values to flags *sometimes* result in error code 1:
    for flag in [
        "--classify",
        "--color",
        "--format",
        "--hyperlink",
        "--indicator-style",
        "--quoting-style",
        "--sort",
        "--time",
    ] {
        new_ucmd!()
            .arg(format!("{flag}=definitely_invalid_value"))
            .fails_with_code(1)
            .no_stdout();
    }
}

/* spellchecker: disable */
#[test]
fn test_localized_possible_values() {
    let test_cases = vec![
        (
            "en_US.UTF-8",
            vec![
                "error: invalid value 'invalid_test_value' for '--color",
                "[possible values:",
            ],
        ),
        (
            "fr_FR.UTF-8",
            vec![
                "erreur : valeur invalide 'invalid_test_value' pour '--color",
                "[valeurs possibles:",
            ],
        ),
    ];

    for (locale, expected_strings) in test_cases {
        // English strings are embedded; other locales must be installed on the system
        if locale != "en_US.UTF-8" && !uutests::util::is_locale_available(locale) {
            println!("Skipping {locale} case: locale not available on this system");
            continue;
        }
        let result = new_ucmd!()
            .env("LANG", locale)
            .env("LC_ALL", locale)
            .arg("--color=invalid_test_value")
            .fails();

        result.code_is(1);
        let stderr = result.stderr_str();
        for expected in expected_strings {
            assert!(stderr.contains(expected));
        }
    }
}
/* spellchecker: enable */

#[test]
fn test_invalid_value_returns_2() {
    // Invalid values to flags *sometimes* result in error code 2:
    for flag in ["--block-size", "--width", "--tab-size"] {
        new_ucmd!()
            .arg(format!("{flag}=definitely_invalid_value"))
            .fails_with_code(2)
            .no_stdout();
    }
}

#[test]
fn test_invalid_numeric_value_is_verbatim() {
    new_ucmd!()
        .env("LC_ALL", "C")
        .arg("--format=007")
        .fails()
        .stderr_contains("invalid argument '007' for '--format'");
    new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .arg("--format=007")
        .fails_with_code(1)
        .stderr_contains("invalid value '007' for '--format");
}

#[test]
fn test_invalid_value_time_style() {
    // This is the only flag which does not raise an error if it is invalid but not actually used:
    new_ucmd!()
        .arg("--time-style=definitely_invalid_value")
        .succeeds()
        .no_stderr();
    // If it is used, error:
    new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .arg("-g")
        .arg("--time-style=definitely_invalid_value")
        .fails_with_code(2)
        .stderr_contains("time-style argument 'definitely_invalid_value'")
        .no_stdout();
    // If it only looks temporarily like it might be used, no error:
    new_ucmd!()
        .arg("-l")
        .arg("--time-style=definitely_invalid_value")
        .arg("--format=single-column")
        .succeeds()
        .no_stderr();
}

#[test]
fn test_time_style_empty_after_posix_prefix() {
    new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .arg("-l")
        .arg("--time-style=posix-")
        .fails_with_code(2)
        .stderr_contains("ls: invalid --time-style argument ''");
}

#[test]
fn test_ls_ls() {
    new_ucmd!().succeeds();
}

#[test]
fn test_ls_help() {
    // Because we have to work around a lot of clap's error handling and
    // modify the exit-code, this is actually non-trivial.
    new_ucmd!()
        .arg("--help")
        .succeeds()
        .stdout_contains("--version")
        .no_stderr();
}

#[test]
fn test_ls_i() {
    new_ucmd!().arg("-i").succeeds();
    new_ucmd!().arg("-il").succeeds();
}

#[test]
fn test_ls_ordering() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("some-dir1");
    at.mkdir("some-dir2");
    at.mkdir("some-dir3");
    at.mkdir("some-dir4");
    at.mkdir("some-dir5");
    at.mkdir("some-dir6");

    scene
        .ucmd()
        .arg("-Rl")
        .succeeds()
        .stdout_matches(&Regex::new("some-dir1:\\ntotal 0").unwrap());
}

#[cfg(all(
    unix,
    feature = "df",
    not(any(target_os = "freebsd", target_os = "openbsd"))
))]
fn get_filesystem_type(scene: &TestScenario, path: &Path) -> String {
    let mut cmd = scene.ccmd("df");
    cmd.args(&["-PT"]).arg(path);
    let output = cmd.succeeds();
    let stdout_str = String::from_utf8_lossy(output.stdout());
    println!("output of stat call ({cmd:?}):\n{stdout_str}");
    let regex_str = r"Filesystem\s+Type\s+.+[\r\n]+([^\s]+)\s+(?<fstype>[^\s]+)\s+";
    let regex = Regex::new(regex_str).unwrap();
    let m = regex.captures(&stdout_str).unwrap();
    let fstype = m["fstype"].to_owned();
    println!("detected fstype: {fstype}");
    fstype
}

#[cfg(all(feature = "truncate", feature = "dd"))]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test] // FIXME: fix this test for FreeBSD and OpenBSD
#[cfg(not(target_os = "openbsd"))]
fn test_ls_allocation_size() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("some-dir1");
    at.touch("some-dir1/empty-file");

    #[cfg(all(unix, feature = "df"))]
    {
        scene
            .ccmd("truncate")
            .arg("-s")
            .arg("4M")
            .arg("some-dir1/file-with-holes")
            .succeeds();

        // fill empty file with zeros
        scene
            .ccmd("dd")
            .arg("if=/dev/zero")
            .arg("of=some-dir1/zero-file")
            .arg("bs=1024")
            .arg("count=4096")
            .succeeds();

        scene
            .ccmd("dd")
            .arg("if=/dev/zero")
            .arg("of=irregular-file")
            .arg("bs=1")
            .arg("count=777")
            .succeeds();

        scene
            .ucmd()
            .arg("-l")
            .arg("--block-size=512")
            .arg("irregular-file")
            .succeeds()
            .stdout_matches(&Regex::new("[^ ] 2 [^ ]").unwrap());

        #[cfg(not(target_os = "freebsd"))]
        let (zero_file_size_4k, zero_file_size_1k, zero_file_size_8k, zero_file_size_4m) =
            match get_filesystem_type(&scene, &scene.fixtures.subdir).as_str() {
                // apparently f2fs (flash friendly fs) accepts small overhead for better performance
                "f2fs" => (4100, 1025, 8200, "4.1M"),
                _ => (4096, 1024, 8192, "4.0M"),
            };

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .arg("-s1")
            .arg("some-dir1")
            .succeeds()
            .stdout_is(format!(
                "total {zero_file_size_4k}\n   0 empty-file\n   0 file-with-holes\n\
                {zero_file_size_4k} zero-file\n"
            ));

        scene
            .ucmd()
            .arg("-sl")
            .arg("some-dir1")
            .succeeds()
            // block size is 0 whereas size/len is 4194304
            .stdout_contains("4194304");

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .arg("-s1")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains("0 empty-file")
            .stdout_contains(format!("{zero_file_size_4k} zero-file"));

        // Test alignment of different block sized files
        let res = scene.ucmd().arg("-si1").arg("some-dir1").succeeds();

        let empty_file_len = String::from_utf8(res.stdout().to_owned())
            .ok()
            .unwrap()
            .lines()
            .nth(1)
            .unwrap()
            .strip_suffix("empty-file")
            .unwrap()
            .len();

        let file_with_holes_len = String::from_utf8(res.stdout().to_owned())
            .ok()
            .unwrap()
            .lines()
            .nth(2)
            .unwrap()
            .strip_suffix("file-with-holes")
            .unwrap()
            .len();

        assert_eq!(empty_file_len, file_with_holes_len);

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .env("LS_BLOCK_SIZE", "8K")
            .env("BLOCK_SIZE", "4K")
            .arg("-s1")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains("total 512")
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains("512 zero-file");

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .env("BLOCK_SIZE", "4K")
            .arg("-s1")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains(format!("total {zero_file_size_1k}"))
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains(format!("{zero_file_size_1k} zero-file"));

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .env("BLOCK_SIZE", "4K")
            .arg("-s1")
            .arg("--si")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains("total 4.2M")
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains("4.2M zero-file");

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .env("BLOCK_SIZE", "4096")
            .arg("-s1")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains(format!("total {zero_file_size_1k}"))
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains(format!("{zero_file_size_1k} zero-file"));

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .env("POSIXLY_CORRECT", "true")
            .arg("-s1")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains(format!("total {zero_file_size_8k}"))
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains(format!("{zero_file_size_8k} zero-file"));

        // -k should make 'ls' ignore the env var
        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .env("BLOCK_SIZE", "4K")
            .arg("-s1k")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains(format!("total {zero_file_size_4k}"))
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains(format!("{zero_file_size_4k} zero-file"));

        // but manually specified blocksize overrides -k
        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .arg("-s1k")
            .arg("--block-size=4K")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains(format!("total {zero_file_size_1k}"))
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains(format!("{zero_file_size_1k} zero-file"));

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .arg("-s1")
            .arg("--block-size=4K")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains(format!("total {zero_file_size_1k}"))
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains(format!("{zero_file_size_1k} zero-file"));

        // si option should always trump the human-readable option
        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .arg("-s1h")
            .arg("--si")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains("total 4.2M")
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains("4.2M zero-file");

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .arg("-s1")
            .arg("--block-size=human-readable")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains(format!("total {zero_file_size_4m}"))
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains(format!("{zero_file_size_4m} zero-file"));

        #[cfg(not(target_os = "freebsd"))]
        scene
            .ucmd()
            .arg("-s1")
            .arg("--block-size=si")
            .arg("some-dir1")
            .succeeds()
            .stdout_contains("total 4.2M")
            .stdout_contains("0 empty-file")
            .stdout_contains("0 file-with-holes")
            .stdout_contains("4.2M zero-file");
    }
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_ls_devices() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("some-dir1");

    // Regex tests correct device ID and correct (no pad) spacing for a single file
    #[cfg(target_vendor = "apple")]
    {
        scene
            .ucmd()
            .arg("-al")
            .arg("/dev/null")
            .succeeds()
            .stdout_matches(&Regex::new("[^ ] 3, 2 [^ ]").unwrap());
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        scene
            .ucmd()
            .arg("-al")
            .arg("/dev/null")
            .succeeds()
            .stdout_matches(&Regex::new("[^ ] 1, 3 [^ ]").unwrap());
    }

    // Tests display alignment against a file (stdout is a link to a tty)
    #[cfg(unix)]
    {
        #[cfg(not(target_os = "android"))]
        let stdout = "/dev/stdout";
        #[cfg(target_os = "android")]
        let stdout = "/proc/self/fd/1";
        let res = scene
            .ucmd()
            .arg("-alL")
            .arg("/dev/null")
            .arg(stdout)
            .succeeds();

        let null_len = String::from_utf8(res.stdout().to_owned())
            .ok()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .strip_suffix("/dev/null")
            .unwrap()
            .len();

        let stdout_len = String::from_utf8(res.stdout().to_owned())
            .ok()
            .unwrap()
            .lines()
            .nth(1)
            .unwrap()
            .strip_suffix(stdout)
            .unwrap()
            .len();

        assert_eq!(stdout_len, null_len);
    }
}

#[cfg(feature = "chmod")]
#[test]
fn test_ls_io_errors() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("some-dir1");
    at.mkdir("some-dir2");
    at.symlink_file("does_not_exist", "some-dir2/dangle");
    at.mkdir("some-dir3");
    at.mkdir("some-dir3/some-dir4");
    at.mkdir("some-dir4");

    scene.ccmd("chmod").arg("000").arg("some-dir1").succeeds();

    scene
        .ucmd()
        .arg("-1")
        .arg("some-dir1")
        .fails_with_code(2)
        .stderr_contains("cannot open directory")
        .stderr_contains("Permission denied");

    scene
        .ucmd()
        .arg("-Li")
        .arg("some-dir2")
        .fails_with_code(1)
        .stderr_contains("cannot access")
        .stderr_contains("No such file or directory")
        .stdout_contains(if cfg!(windows) { "dangle" } else { "? dangle" });

    scene
        .ccmd("chmod")
        .arg("000")
        .arg("some-dir3/some-dir4")
        .succeeds();

    scene
        .ucmd()
        .arg("-laR")
        .arg("some-dir3")
        .fails_with_code(1)
        .stderr_contains("some-dir4")
        .stderr_contains("cannot open directory")
        .stderr_contains("Permission denied")
        .stdout_contains("some-dir4");

    // don't double print on dangling link metadata errors
    scene
        .ucmd()
        .arg("-iRL")
        .arg("some-dir2")
        .fails()
        .stderr_does_not_contain(
            "ls: cannot access 'some-dir2/dangle': No such file or directory\nls: cannot access 'some-dir2/dangle': No such file or directory"
        );

    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;

        at.touch("some-dir4/bad-fd.txt");
        let fd1 = at.open("some-dir4/bad-fd.txt");
        let fd2 = rustix::io::dup(dbg!(&fd1)).unwrap();
        drop(fd1); //close

        // on the mac and in certain Linux containers bad fds are typed as dirs,
        // however sometimes bad fds are typed as links and directory entry on links won't fail
        if PathBuf::from(format!("/dev/fd/{}", fd2.as_raw_fd())).is_dir() {
            scene
                .ucmd()
                .arg("-alR")
                .arg(format!("/dev/fd/{}", fd2.as_raw_fd()))
                .fails()
                .stderr_contains(format!(
                    "cannot open directory '/dev/fd/{}': Bad file descriptor",
                    fd2.as_raw_fd()
                ))
                .stdout_does_not_contain(format!("{}:\n", fd2.as_raw_fd()));

            scene
                .ucmd()
                .arg("-RiL")
                .arg(format!("/dev/fd/{}", fd2.as_raw_fd()))
                .fails()
                .stderr_contains(format!("cannot open directory '/dev/fd/{}': Bad file descriptor", fd2.as_raw_fd()))
                // don't double print bad fd errors
                .stderr_does_not_contain(format!("ls: cannot open directory '/dev/fd/{0}': Bad file descriptor\nls: cannot open directory '/dev/fd/{0}': Bad file descriptor", fd2.as_raw_fd()));
        } else {
            scene
                .ucmd()
                .arg("-alR")
                .arg(format!("/dev/fd/{}", fd2.as_raw_fd()))
                .succeeds();

            scene
                .ucmd()
                .arg("-RiL")
                .arg(format!("/dev/fd/{}", fd2.as_raw_fd()))
                .succeeds();
        }

        scene
            .ucmd()
            .arg("-alL")
            .arg(format!("/dev/fd/{}", fd2.as_raw_fd()))
            .succeeds();

        drop(fd2); //close
    }
}

#[test]
fn test_ls_only_dirs_formatting() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("some-dir1");
    at.mkdir("some-dir2");
    at.mkdir("some-dir3");

    #[cfg(unix)]
    {
        scene.ucmd().arg("-1").arg("-R").succeeds().stdout_only(
            ".:\nsome-dir1\nsome-dir2\nsome-dir3\n\n./some-dir1:\n\n./some-dir2:\n\n./some-dir3:\n",
        );
    }
    #[cfg(windows)]
    {
        scene.ucmd().arg("-1").arg("-R").succeeds().stdout_only(
            ".:\nsome-dir1\nsome-dir2\nsome-dir3\n\n.\\some-dir1:\n\n.\\some-dir2:\n\n.\\some-dir3:\n",
        );
    }
}

#[test]
fn test_ls_walk_glob() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(".test-1");
    at.mkdir("some-dir");
    at.touch(
        Path::new("some-dir")
            .join("test-2~")
            .as_os_str()
            .to_str()
            .unwrap(),
    );

    #[allow(clippy::trivial_regex)]
    let re_pwd = Regex::new(r"^\.\n").unwrap();

    scene
        .ucmd()
        .arg("-1")
        .arg("--ignore-backups")
        .arg("some-dir")
        .succeeds()
        .stdout_does_not_contain("test-2~")
        .stdout_does_not_contain("..")
        .stdout_does_not_match(&re_pwd);
}

#[test]
#[cfg(unix)]
fn test_ls_a() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(".test-1");
    at.mkdir("some-dir");
    at.touch(
        Path::new("some-dir")
            .join(".test-2")
            .as_os_str()
            .to_str()
            .unwrap(),
    );

    #[allow(clippy::trivial_regex)]
    let re_pwd = Regex::new(r"^\.\n").unwrap();

    // Using the present working directory
    scene
        .ucmd()
        .arg("-1")
        .succeeds()
        .stdout_does_not_contain(".test-1")
        .stdout_does_not_contain("..")
        .stdout_does_not_match(&re_pwd);

    scene
        .ucmd()
        .arg("-a")
        .arg("-1")
        .succeeds()
        .stdout_contains(".test-1")
        .stdout_contains("..")
        .stdout_matches(&re_pwd);

    scene
        .ucmd()
        .arg("-A")
        .arg("-1")
        .succeeds()
        .stdout_contains(".test-1")
        .stdout_does_not_contain("..")
        .stdout_does_not_match(&re_pwd);

    // Using a subdirectory
    scene
        .ucmd()
        .arg("-1")
        .arg("some-dir")
        .succeeds()
        .stdout_does_not_contain(".test-2")
        .stdout_does_not_contain("..")
        .stdout_does_not_match(&re_pwd);

    scene
        .ucmd()
        .arg("-a")
        .arg("-1")
        .arg("some-dir")
        .succeeds()
        .stdout_contains(".test-2")
        .stdout_contains("..")
        .no_stderr()
        .stdout_matches(&re_pwd);

    scene
        .ucmd()
        .arg("-A")
        .arg("-1")
        .arg("some-dir")
        .succeeds()
        .stdout_contains(".test-2")
        .stdout_does_not_contain("..")
        .stdout_does_not_match(&re_pwd);
}

#[test]
fn test_ls_width() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("test-width-1"));
    at.touch(at.plus("test-width-2"));
    at.touch(at.plus("test-width-3"));
    at.touch(at.plus("test-width-4"));

    for option in [
        "-w 100",
        "-w=100",
        "--width=100",
        "--width 100",
        "--wid=100",
    ] {
        scene
            .ucmd()
            .args(&option.split(' ').collect::<Vec<_>>())
            .arg("-C")
            .succeeds()
            .stdout_only("test-width-1  test-width-2  test-width-3  test-width-4\n");
    }

    for option in ["-w 50", "-w=50", "--width=50", "--width 50", "--wid=50"] {
        scene
            .ucmd()
            .args(&option.split(' ').collect::<Vec<_>>())
            .arg("-C")
            .succeeds()
            .stdout_only("test-width-1  test-width-3\ntest-width-2  test-width-4\n");
    }

    for option in ["-w 25", "-w=25", "--width=25", "--width 25", "--wid=25"] {
        scene
            .ucmd()
            .args(&option.split(' ').collect::<Vec<_>>())
            .arg("-C")
            .succeeds()
            .stdout_only("test-width-1\ntest-width-2\ntest-width-3\ntest-width-4\n");
    }

    for option in ["-w 0", "-w=0", "--width=0", "--width 0", "--wid=0"] {
        scene
            .ucmd()
            .args(&option.split(' ').collect::<Vec<_>>())
            .arg("-C")
            .succeeds()
            .stdout_only("test-width-1  test-width-2  test-width-3  test-width-4\n");
    }

    for option in [
        "-w 062",
        "-w=062",
        "--width=062",
        "--width 062",
        "--wid=062",
    ] {
        scene
            .ucmd()
            .args(&option.split(' ').collect::<Vec<_>>())
            .arg("-C")
            .succeeds()
            .stdout_only("test-width-1  test-width-3\ntest-width-2  test-width-4\n");
    }

    for option in [
        "-w 100000000000000",
        "-w=100000000000000",
        "--width=100000000000000",
        "--width 100000000000000",
        "-w 07777777777777777777",
        "-w=07777777777777777777",
        "--width=07777777777777777777",
        "--width 07777777777777777777",
    ] {
        scene
            .ucmd()
            .args(&option.split(' ').collect::<Vec<_>>())
            .arg("-C")
            .succeeds()
            .stdout_only("test-width-1  test-width-2  test-width-3  test-width-4\n");
    }
    scene
        .ucmd()
        .arg("-w=bad")
        .arg("-C")
        .fails()
        .stderr_contains("invalid line width");

    for option in ["-w 1a", "-w=1a", "--width=1a", "--width 1a", "--wid 1a"] {
        scene
            .ucmd()
            .args(&option.split(' ').collect::<Vec<_>>())
            .arg("-C")
            .fails()
            .stderr_only("ls: invalid line width: '1a'\n");
    }
}

#[test]
fn test_ls_columns() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("test-columns-1"));
    at.touch(at.plus("test-columns-2"));
    at.touch(at.plus("test-columns-3"));
    at.touch(at.plus("test-columns-4"));

    // Columns is the default
    let result = scene.ucmd().succeeds();

    result.stdout_only("test-columns-1\ntest-columns-2\ntest-columns-3\ntest-columns-4\n");

    for option in COLUMN_ARGS {
        let result = scene.ucmd().arg(option).succeeds();
        result.stdout_only("test-columns-1\ttest-columns-2\ttest-columns-3\ttest-columns-4\n");
    }

    for option in COLUMN_ARGS {
        scene
            .ucmd()
            .arg("-w=40")
            .arg(option)
            .succeeds()
            .stdout_only("test-columns-1\ttest-columns-3\ntest-columns-2\ttest-columns-4\n");
    }

    // On windows we are always able to get the terminal size, so we can't simulate falling back to the
    // environment variable.
    #[cfg(not(windows))]
    {
        for option in COLUMN_ARGS {
            scene
                .ucmd()
                .env("COLUMNS", "40")
                .arg(option)
                .succeeds()
                .stdout_only("test-columns-1\ttest-columns-3\ntest-columns-2\ttest-columns-4\n");
        }

        scene
            .ucmd()
            .env("COLUMNS", "garbage")
            .arg("-C")
            .succeeds()
            .stdout_is("test-columns-1\ttest-columns-2\ttest-columns-3\ttest-columns-4\n")
            .stderr_is("ls: ignoring invalid width in environment variable COLUMNS: 'garbage'\n");
    }
    scene
        .ucmd()
        .arg("-Cw0")
        .succeeds()
        .stdout_only("test-columns-1  test-columns-2  test-columns-3  test-columns-4\n");
    scene
        .ucmd()
        .arg("-mw0")
        .succeeds()
        .stdout_only("test-columns-1, test-columns-2, test-columns-3, test-columns-4\n");
}

#[test]
fn test_ls_across() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("test-across-1"));
    at.touch(at.plus("test-across-2"));
    at.touch(at.plus("test-across-3"));
    at.touch(at.plus("test-across-4"));

    for option in ACROSS_ARGS {
        let result = scene.ucmd().arg(option).succeeds();
        // Because the test terminal has width 0, this is the same output as
        // the columns option.
        result.stdout_only("test-across-1  test-across-2  test-across-3  test-across-4\n");
    }

    for option in ACROSS_ARGS {
        // Because the test terminal has width 0, this is the same output as
        // the columns option.
        scene
            .ucmd()
            .arg("-w=30")
            .arg(option)
            .succeeds()
            .stdout_only("test-across-1  test-across-2\ntest-across-3  test-across-4\n");
    }
}

#[test]
fn test_ls_commas() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("test-commas-1"));
    at.touch(at.plus("test-commas-2"));
    at.touch(at.plus("test-commas-3"));
    at.touch(at.plus("test-commas-4"));

    for option in COMMA_ARGS {
        let result = scene.ucmd().arg(option).succeeds();
        result.stdout_only("test-commas-1, test-commas-2, test-commas-3, test-commas-4\n");
    }

    for option in COMMA_ARGS {
        scene
            .ucmd()
            .arg("-w=30")
            .arg(option)
            .succeeds()
            .stdout_only("test-commas-1, test-commas-2,\ntest-commas-3, test-commas-4\n");
    }
    for option in COMMA_ARGS {
        scene
            .ucmd()
            .arg("-w=45")
            .arg(option)
            .succeeds()
            .stdout_only("test-commas-1, test-commas-2, test-commas-3,\ntest-commas-4\n");
    }

    at.touch("a");
    at.touch("bb");
    at.touch("c");
    for (args, expected) in [
        (vec!["-m", "-w5", "a", "bb"], "a, bb\n"),
        (vec!["-m", "-w5", "a", "bb", "c"], "a,\nbb, c\n"),
    ] {
        scene.ucmd().args(&args).succeeds().stdout_only(expected);
    }

    #[cfg(unix)]
    {
        at.touch("com,ma");
        for (style, expected) in [("shell", "'com,ma'"), ("escape", "com\\,ma")] {
            scene
                .ucmd()
                .env("LC_ALL", "C")
                .args(&["-m", &format!("--quoting-style={style}"), "com,ma"])
                .succeeds()
                .stdout_only(format!("{expected}\n"));
        }

        at.touch("n\nl");
        for (args, expected) in [
            (vec!["-m", "n\nl"], "n?l\n"),
            (vec!["-m", "--show-control-chars", "n\nl"], "n\nl\n"),
        ] {
            scene.ucmd().args(&args).succeeds().stdout_only(expected);
        }
    }
}

#[test]
fn test_ls_zero() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("0-test-zero");
    at.touch(at.plus("2-test-zero"));
    at.touch(at.plus("3-test-zero"));

    let ignored_opts = [
        "--quoting-style=c",
        "--color=always",
        "-m",
        "--hide-control-chars",
    ];

    scene
        .ucmd()
        .arg("--zero")
        .succeeds()
        .stdout_only("0-test-zero\x002-test-zero\x003-test-zero\x00");

    for opt in ignored_opts {
        scene
            .ucmd()
            .args(&[opt, "--zero"])
            .succeeds()
            .stdout_only("0-test-zero\x002-test-zero\x003-test-zero\x00");
    }

    scene
        .ucmd()
        .args(&["--zero", "--quoting-style=c"])
        .succeeds()
        .stdout_only("\"0-test-zero\"\x00\"2-test-zero\"\x00\"3-test-zero\"\x00");

    let result = scene.ucmd().args(&["--zero", "--color=always"]).succeeds();
    assert_eq!(
        result.stdout_str(),
        "\u{1b}[0m\u{1b}[01;34m0-test-zero\x1b[0m\x002-test-zero\x003-test-zero\x00"
    );

    scene
        .ucmd()
        .args(&["--zero", "-m"])
        .succeeds()
        .stdout_only("0-test-zero, 2-test-zero, 3-test-zero\x00");

    scene
        .ucmd()
        .args(&["--zero", "--hide-control-chars"])
        .succeeds()
        .stdout_only("0-test-zero\x002-test-zero\x003-test-zero\x00");

    scene
        .ucmd()
        .args(&["--zero", "--quoting-style=c", "--zero"])
        .succeeds()
        .stdout_only("0-test-zero\x002-test-zero\x003-test-zero\x00");

    #[cfg(unix)]
    {
        at.touch(at.plus("1\ntest-zero"));

        let ignored_opts = [
            "--quoting-style=c",
            "--color=always",
            "--color=alway",
            "--color=al",
            "-m",
            "--hide-control-chars",
        ];

        scene
            .ucmd()
            .arg("--zero")
            .succeeds()
            .stdout_only("0-test-zero\x001\ntest-zero\x002-test-zero\x003-test-zero\x00");

        for opt in ignored_opts {
            scene
                .ucmd()
                .args(&[opt, "--zero"])
                .succeeds()
                .stdout_only("0-test-zero\x001\ntest-zero\x002-test-zero\x003-test-zero\x00");
        }

        scene
            .ucmd()
            .args(&["--zero", "--quoting-style=c"])
            .succeeds()
            .stdout_only(
                "\"0-test-zero\"\x00\"1\\ntest-zero\"\x00\"2-test-zero\"\x00\"3-test-zero\"\x00",
            );

        let result = scene.ucmd().args(&["--zero", "--color=always"]).succeeds();
        assert_eq!(
            result.stdout_str(),
            "\u{1b}[0m\u{1b}[01;34m0-test-zero\x1b[0m\x001\ntest-zero\x002-test-zero\x003-test-zero\x00",
        );

        scene
            .ucmd()
            .args(&["--zero", "-m"])
            .succeeds()
            .stdout_only("0-test-zero, 1\ntest-zero, 2-test-zero, 3-test-zero\x00");

        scene
            .ucmd()
            .args(&["--zero", "--hide-control-chars"])
            .succeeds()
            .stdout_only("0-test-zero\x001?test-zero\x002-test-zero\x003-test-zero\x00");
    }

    scene
        .ucmd()
        .args(&["-l", "--zero"])
        .succeeds()
        .stdout_contains("total ");
}

#[test]
fn test_ls_commas_trailing() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("test-commas-trailing-2"));

    at.touch(at.plus("test-commas-trailing-1"));
    at.append(
        "test-commas-trailing-1",
        &(0..2000)
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join("\n"),
    );

    scene
        .ucmd()
        .arg("-sm")
        .arg("./test-commas-trailing-1")
        .arg("./test-commas-trailing-2")
        .succeeds()
        .stdout_matches(&Regex::new(r"\S\n$").unwrap());
}

#[test]
fn test_ls_long() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("test-long"));

    #[cfg(not(windows))]
    let regex = r"[-bcCdDlMnpPsStTx?]([r-][w-][xt-]){3}.*";
    #[cfg(windows)]
    let regex = r"[-dl](r[w-]x){3}.*";

    let re = &Regex::new(regex).unwrap();

    for arg in LONG_ARGS {
        let result = scene.ucmd().arg(arg).arg("test-long").succeeds();
        result.stdout_matches(re);
    }
}

#[cfg(not(windows))]
#[test]
#[cfg(not(feature = "selinux"))]
// Disabled on the SELinux runner for now
fn test_ls_long_format() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir(at.plus("test-long-dir"));
    at.touch(at.plus("test-long-dir/test-long-file"));
    at.mkdir(at.plus("test-long-dir/test-long-dir"));

    // Assuming sane username do not have spaces within them.
    // A line of the output should be:
    // One of the characters -bcCdDlMnpPsStTx?
    // rwx, with - for missing permissions, thrice.
    // Zero or one "." for indicating a file with security context
    // A number, preceded by column whitespace, and followed by a single space.
    // A username, currently [^ ], followed by column whitespace, twice (or thrice for Hurd).
    // A number, followed by a single space.
    // A month, followed by a single space.
    // A day, preceded by column whitespace, and followed by a single space.
    // Either a year or a time, currently [0-9:]+, preceded by column whitespace,
    // and followed by a single space.
    // Whatever comes after is irrelevant to this specific test.
    let re = &Regex::new(
            r"\n[-bcCdDlMnpPsStTx?]([r-][w-][xt-]){3}[.+]? +\d+ [^ ]+ +[^ ]+( +[^ ]+)? +\d+ [A-Z][a-z]{2} {0,2}\d{0,2} {0,2}[0-9:]+ "
        ).unwrap();

    for arg in LONG_ARGS {
        scene
            .ucmd()
            .arg(arg)
            .arg("test-long-dir")
            .succeeds()
            .stdout_matches(re);
    }

    // This checks for the line with the .. entry. The uname and group should be digits.
    scene.ucmd().arg("-lan").arg("test-long-dir").succeeds().stdout_matches(&Regex::new(
        r"\nd([r-][w-][xt-]){3}[.+]? +\d+ \d+ +\d+( +\d+)? +\d+ [A-Z][a-z]{2} {0,2}\d{0,2} {0,2}[0-9:]+ \.\."
    ).unwrap());
}

#[test]
fn test_ls_long_padding_of_size_column_with_multiple_files() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("dir");
    at.touch("dir/a");
    at.touch("dir/b");

    ucmd.arg("-l")
        .arg("dir")
        .succeeds()
        .stdout_contains(" 0 ")
        .stdout_does_not_contain("  0 ");
}

/// This test tests `ls -laR --color`.
/// This test is mainly about coloring, but, the recursion, symlink `->` processing,
/// and `.` and `..` being present in `-a` all need to work for the test to pass.
/// This test does not really test anything provided by `-l` but the file names and symlinks.
#[cfg(all(feature = "ln", feature = "mkdir", feature = "touch"))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(all(feature = "ln", feature = "mkdir", feature = "touch"))]
#[allow(clippy::items_after_statements)]
fn test_ls_long_symlink_color() {
    // If you break this test after breaking mkdir, touch, or ln, do not be alarmed!
    // This test is made for ls, but it attempts to run those utils in the process.

    // Having Some([2, 0]) in a color basically means that "it has the same color as whatever
    // is in the 2nd expected output, the 0th color", where the 0th color is the name color, and
    // the 1st color is the target color, in a fixed-size array of size 2.
    // Basically these are references to be used for indexing the `colors` vector defined below.
    type ColorReference = Option<[usize; 2]>;

    // The string between \x1b[ and m
    type Color = String;

    // The string between the color start and the color end is the file name itself.
    type Name = String;

    let scene = TestScenario::new(util_name!());

    // .
    // ├── dir1
    // │   ├── file1
    // │   ├── dir2
    // │   │   └── dir3
    // │   ├── ln-dir-invalid -> dir1/dir2
    // │   ├── ln-up2 -> ../..
    // │   └── ln-root -> /
    // ├── ln-file1 -> dir1/file1
    // ├── ln-file-invalid -> dir1/invalid-target
    // └── ln-dir3 -> ./dir1/dir2/dir3
    prepare_folder_structure(&scene);

    // We memoize the colors so we can refer to them later.
    // Each entry will be the colors of the link name and link target of a specific output.
    let mut colors: Vec<[Color; 2]> = vec![];

    // The contents of each tuple are the expected colors and names for the link and target.
    // We will loop over the ls output and compare to those.
    // None values mean that we do not know what color to expect yet, as LS_COLOR might
    // be set differently, and as different implementations of ls may use different codes,
    // for example, our ls uses `[1;36m` while the GNU ls uses `[01;36m`.
    //
    // These have been sorting according to default ls sort, and this affects the order of
    // discovery of colors, so be very careful when changing directory/file names being created.
    let expected_output: [(ColorReference, &str, ColorReference, &str); 6] = [
        // We don't know what colors are what the first time we meet a link.
        (None, "ln-dir3", None, "./dir1/dir2/dir3"),
        // We have acquired [0, 0], which should be the link color,
        // and [0, 1], which should be the dir color, and we can compare to them from now on.
        (None, "ln-file-invalid", Some([1, 1]), "dir1/invalid-target"),
        // We acquired [1, 1], the non-existent color.
        (Some([0, 0]), "ln-file1", None, "dir1/file1"),
        (Some([1, 1]), "ln-dir-invalid", Some([1, 1]), "dir1/dir2"),
        (Some([0, 0]), "ln-root", Some([0, 1]), "/"),
        (Some([0, 0]), "ln-up2", None, "../.."),
    ];

    // We are only interested in lines or the ls output that are symlinks. These start with "lrwx".
    // Use --file-type to ensure symlink targets are stat'd and colored
    let result = scene
        .ucmd()
        .arg("-laR")
        .arg("--color")
        .arg("--file-type")
        .arg(".")
        .succeeds();
    let mut result_lines = result
        .stdout_str()
        .lines()
        .filter(|line| line.starts_with("lrwx"))
        .enumerate();

    // For each enumerated line, we assert that the output of ls matches the expected output.
    //
    // The unwraps within get_index_name_target will panic if a line starting lrwx does
    // not have `colored_name -> target` within it.
    while let Some((i, name, target)) = get_index_name_target(&mut result_lines) {
        // The unwraps within capture_colored_string will panic if the name/target's color
        // format is invalid.
        dbg!(&name);
        dbg!(&target);
        let (matched_name_color, matched_name) = capture_colored_string(&name);
        let (matched_target_color, matched_target) = capture_colored_string(&target);

        colors.push([matched_name_color, matched_target_color]);

        // We borrow them again after having moved them. This unwrap will never panic.
        let [matched_name_color, matched_target_color] = colors.last().unwrap();

        // We look up the Colors that are expected in `colors` using the ColorReferences
        // stored in `expected_output`.
        let expected_name_color = expected_output[i]
            .0
            .map(|color_reference| colors[color_reference[0]][color_reference[1]].as_str());
        let expected_target_color = expected_output[i]
            .2
            .map(|color_reference| colors[color_reference[0]][color_reference[1]].as_str());

        // This is the important part. The asserts inside assert_names_and_colors_are_equal
        // will panic if the colors or names do not match the expected colors or names.
        // Keep in mind an expected color `Option<&str>` of None can mean either that we
        // don't expect any color here, as in `expected_output[2], or don't know what specific
        // color to expect yet, as in expected_output[0:1].
        dbg!(&colors);
        assert_names_and_colors_are_equal(
            matched_name_color,
            expected_name_color,
            &matched_name,
            expected_output[i].1,
            matched_target_color,
            expected_target_color,
            &matched_target,
            expected_output[i].3,
        );
    }

    // End of test, only definitions of the helper functions used above follows...

    fn get_index_name_target<'a, I>(lines: &mut I) -> Option<(usize, Name, Name)>
    where
        I: Iterator<Item = (usize, &'a str)>,
    {
        match lines.next() {
            Some((c, s)) => {
                // `name` is whatever comes between \x1b (inclusive) and the arrow.
                let name = String::from("\x1b")
                    + s.split(" -> ")
                        .next()
                        .unwrap()
                        .split(" \x1b")
                        .last()
                        .unwrap();
                // `target` is whatever comes after the arrow.
                let target = s.split(" -> ").last().unwrap().to_string();
                Some((c, name, target))
            }
            None => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn assert_names_and_colors_are_equal(
        name_color: &str,
        expected_name_color: Option<&str>,
        name: &str,
        expected_name: &str,
        target_color: &str,
        expected_target_color: Option<&str>,
        target: &str,
        expected_target: &str,
    ) {
        // Names are always compared.
        assert_eq!(name, expected_name);
        // ln stores symlink targets with `\` on Windows.
        assert_eq!(
            target,
            expected_target.replace('/', std::path::MAIN_SEPARATOR_STR)
        );

        // Colors are only compared when we have inferred what color we are looking for.
        if let Some(name) = expected_name_color {
            assert_eq!(name_color, name);
        }
        if let Some(name) = expected_target_color {
            assert_eq!(target_color, name);
        }
    }

    fn capture_colored_string(input: &str) -> (Color, Name) {
        // Input can be:
        // \u{1b}[0m\u{1b}[01;36mln-dir3\u{1b}[0m
        // \u{1b}[0m\u{1b}[01;34m./dir1/dir2/dir3\u{1b}[0m
        // \u{1b}[0m\u{1b}[01;36mln-file-invalid\u{1b}[0m
        // \u{1b}[01;36mdir1/invalid-target\u{1b}[0m
        let colored_name = Regex::new(r"(?:\x1b\[0m\x1b)?\[([0-9;]+)m(.+)\x1b\[0m").unwrap();
        match colored_name.captures(input) {
            Some(captures) => {
                dbg!(captures.get(1).unwrap().as_str().to_string());
                dbg!(captures.get(2).unwrap().as_str().to_string());
                (
                    captures.get(1).unwrap().as_str().to_string(),
                    captures.get(2).unwrap().as_str().to_string(),
                )
            }
            None => (String::new(), input.to_string()),
        }
    }

    fn prepare_folder_structure(scene: &TestScenario) {
        // There is no way to change directory in the CI, so this is the best we can do.
        // Also, keep in mind that windows might require privilege to symlink directories.
        //
        // We use scene.ccmd instead of scene.fixtures because we care about relative symlinks.
        // So we're going to try out the built mkdir, touch, and ln here, and we expect them to succeed.
        scene.ccmd("mkdir").arg("dir1").succeeds();
        scene.ccmd("mkdir").arg("dir1/dir2").succeeds();
        scene.ccmd("mkdir").arg("dir1/dir2/dir3").succeeds();
        scene.ccmd("touch").arg("dir1/file1").succeeds();

        scene
            .ccmd("ln")
            .arg("-s")
            .arg("dir1/dir2")
            .arg("dir1/ln-dir-invalid")
            .succeeds();
        scene
            .ccmd("ln")
            .arg("-s")
            .arg("./dir1/dir2/dir3")
            .arg("ln-dir3")
            .succeeds();
        scene
            .ccmd("ln")
            .arg("-s")
            .arg("../..")
            .arg("dir1/ln-up2")
            .succeeds();
        scene
            .ccmd("ln")
            .arg("-s")
            .arg("/")
            .arg("dir1/ln-root")
            .succeeds();
        scene
            .ccmd("ln")
            .arg("-s")
            .arg("dir1/file1")
            .arg("ln-file1")
            .succeeds();
        scene
            .ccmd("ln")
            .arg("-s")
            .arg("dir1/invalid-target")
            .arg("ln-file-invalid")
            .succeeds();
    }
}

/// This test is for "ls -l --color=auto|--color=always"
/// We use "--color=always" as the colors are the same regardless of the color option being "auto" or "always"
/// tests whether the specific color of the target and the `dangling_symlink` are equal and checks
/// whether checks whether ls outputs the correct path for the symlink and the file it points to and applies the color code to it.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_long_dangling_symlink_color() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir1");
    at.symlink_dir("foo", "dir1/dangling_symlink");
    let ls_colors = "ln=target:or=40:mi=34";
    let result = ts
        .ucmd()
        .env("LS_COLORS", ls_colors)
        .arg("-l")
        .arg("--color=always")
        .arg("dir1/dangling_symlink")
        .succeeds();

    let stdout = result.stdout_str();
    // Ensure dangling link name uses `or=` and target uses `mi=`.
    let name_regex =
        Regex::new(r"(?:\x1b\[[0-9;]*m)*\x1b\[([0-9;]*)mdir1/dangling_symlink\x1b\[0m").unwrap();
    let target_path = regex::escape(&at.plus_as_string("foo"));
    let target_pattern = format!(r"(?:\x1b\[[0-9;]*m)*\x1b\[([0-9;]*)m{target_path}\x1b\[0m");
    let target_regex = Regex::new(&target_pattern).unwrap();

    let name_caps = name_regex
        .captures(stdout)
        .expect("failed to capture dangling symlink name color");
    let target_caps = target_regex
        .captures(stdout)
        .expect("failed to capture dangling target color");

    let name_color = name_caps.get(1).unwrap().as_str();
    let target_color = target_caps.get(1).unwrap().as_str();

    assert_eq!(name_color, "40");
    assert_eq!(target_color, "34");
}

/// Mirrors GNU `tests/ls/ls-misc.pl::sl-dangle3`.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_dangling_symlink_or_and_missing_colors() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.symlink_file("nowhere", "dangling");

    let stdout = ts
        .ucmd()
        .env("LS_COLORS", "ln=target:or=40:mi=34")
        .arg("-o")
        .arg("--time-style=+:TIME:")
        .arg("--color=always")
        .arg("dangling")
        .succeeds()
        .stdout_str()
        .to_string();

    let color_regex = Regex::new(
        r"\x1b\[0m\x1b\[(?P<link>[0-9;]*)mdangling\x1b\[0m -> \x1b\[(?P<target>[0-9;]*)m",
    )
    .unwrap();
    let captures = color_regex
        .captures(&stdout)
        .expect("failed to capture dangling colors");

    assert_eq!(captures.name("link").unwrap().as_str(), "40");
    assert_eq!(captures.name("target").unwrap().as_str(), "34");
}

#[test]
#[cfg(unix)]
fn test_ls_symlink_to_dir_with_mi_colors() {
    // When LS_COLORS contains mi=, ln=, di=, ls -lp should stat the symlink target,
    // color the link with ln color, the target with di color, and append '/' to the target.
    use std::os::unix::fs::symlink;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("target_dir");
    symlink("target_dir", at.plus("link")).unwrap();

    let stdout = ts
        .ucmd()
        .env("LS_COLORS", "mi=41:ln=1;36:di=1;34")
        .arg("-lp")
        .arg("--color=always")
        .arg("link")
        .succeeds()
        .stdout_str()
        .to_string();

    // Regex to capture link color and target color
    let color_regex = Regex::new(
        r"\x1b\[0m\x1b\[(?P<link>[0-9;]*)[m]link\x1b\[0m -> \x1b\[(?P<target>[0-9;]*)[m]target_dir\x1b\[0m/",
    )
    .unwrap();
    let captures = color_regex
        .captures(&stdout)
        .expect("failed to capture symlink colors");

    assert_eq!(captures.name("link").unwrap().as_str(), "1;36");
    assert_eq!(captures.name("target").unwrap().as_str(), "1;34");
}

/// Mirrors GNU `tests/ls/ls-misc.pl::sl-dangle4`.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_dangling_symlink_ln_or_priority() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.symlink_file("nowhere", "dangling");

    let stdout = ts
        .ucmd()
        .env("LS_COLORS", "ln=34:mi=35:or=36")
        .arg("-o")
        .arg("--time-style=+:TIME:")
        .arg("--color=always")
        .arg("dangling")
        .succeeds()
        .stdout_str()
        .to_string();

    let color_regex = Regex::new(
        r"\x1b\[0m\x1b\[(?P<link>[0-9;]*)mdangling\x1b\[0m -> \x1b\[(?P<target>[0-9;]*)m",
    )
    .unwrap();
    let captures = color_regex
        .captures(&stdout)
        .expect("failed to capture dangling colors");
    assert_eq!(captures.name("link").unwrap().as_str(), "36");
    assert_eq!(captures.name("target").unwrap().as_str(), "35");
}

/// Mirrors GNU `tests/ls/ls-misc.pl::sl-dangle5`.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_dangling_symlink_ln_and_missing_colors() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.symlink_file("nowhere", "dangling");

    let stdout = ts
        .ucmd()
        .env("LS_COLORS", "ln=34:mi=35")
        .arg("-o")
        .arg("--time-style=+:TIME:")
        .arg("--color=always")
        .arg("dangling")
        .succeeds()
        .stdout_str()
        .to_string();

    let color_regex = Regex::new(
        r"\x1b\[0m\x1b\[(?P<link>[0-9;]*)mdangling\x1b\[0m -> \x1b\[(?P<target>[0-9;]*)m",
    )
    .unwrap();
    let captures = color_regex
        .captures(&stdout)
        .expect("failed to capture dangling colors");
    assert_eq!(captures.name("link").unwrap().as_str(), "34");
    assert_eq!(captures.name("target").unwrap().as_str(), "35");
}

/// Mirrors GNU `tests/ls/ls-misc.pl::sl-dangle7`.
#[test]
fn test_ls_dangling_symlink_blank_or_still_emits_reset() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.symlink_file("nowhere", "dangling");

    let stdout = ts
        .ucmd()
        .env("LS_COLORS", "ln=target:or=:ex=:")
        .arg("--color=always")
        .arg("dangling")
        .succeeds()
        .stdout_str()
        .to_string();

    assert!(
        stdout.contains("\u{1b}[0m\u{1b}[mdangling\u{1b}[0m"),
        "unexpected output: {stdout:?}"
    );
}

/// Mirrors GNU `tests/ls/ls-misc.pl::sl-dangle9`.
#[test]
fn test_ls_dangling_symlink_blank_or_in_directory_listing() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");
    at.symlink_file("nowhere", "dir/entry");

    let stdout = ts
        .ucmd()
        .env("LS_COLORS", "ln=target:or=:ex=:")
        .arg("--color=always")
        .arg("dir")
        .succeeds()
        .stdout_str()
        .to_string();

    assert!(
        stdout.contains("\u{1b}[0m\u{1b}[mentry\u{1b}[0m"),
        "unexpected output: {stdout:?}"
    );
}

/// Mirrors GNU `tests/ls/ls-misc.pl::sl-dangle8`.
#[test]
fn test_ls_dangling_symlink_uses_ln_when_or_blank() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.symlink_file("nowhere", "dangling");

    let stdout = ts
        .ucmd()
        .env("LS_COLORS", "ln=1;36:or=:")
        .arg("--color=always")
        .arg("dangling")
        .succeeds()
        .stdout_str()
        .to_string();

    assert!(
        stdout.contains("\u{1b}[0m\u{1b}[1;36mdangling\u{1b}[0m"),
        "unexpected output: {stdout:?}"
    );
}

/// Mirrors GNU `tests/ls/ls-misc.pl::sl-dangle6`.
#[test]
fn test_ls_directory_dangling_symlink_uses_ln_when_or_blank() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");
    at.symlink_file("nowhere", "dir/entry");

    let stdout = ts
        .ucmd()
        .env("LS_COLORS", "ln=1;36:or=:")
        .arg("--color=always")
        .arg("dir")
        .succeeds()
        .stdout_str()
        .to_string();

    assert!(
        stdout.contains("\u{1b}[0m\u{1b}[1;36mentry\u{1b}[0m"),
        "unexpected output: {stdout:?}"
    );
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_ls_long_total_size() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("test-long"));
    at.append("test-long", "1");
    at.touch(at.plus("test-long2"));
    at.append("test-long2", "2");

    #[cfg(unix)]
    let (total_kib, total_bytes) = {
        let blocks = at.metadata("test-long").blocks() + at.metadata("test-long2").blocks();
        (blocks.div_ceil(2), blocks * 512)
    };
    #[cfg(not(unix))]
    let (total_kib, total_bytes) = (2, 2);
    let expected_total = format!("total {total_kib}");
    // Keep independent formatting checks for the usual allocation and non-Unix totals.
    let (expected_human, expected_si) = match total_bytes {
        8192 => ("total 8.0K".to_owned(), "total 8.2k".to_owned()),
        2 => ("total 2".to_owned(), "total 2".to_owned()),
        _ => (
            format!("total {}", human_readable(total_bytes, SizeFormat::Binary)),
            format!("total {}", human_readable(total_bytes, SizeFormat::Decimal)),
        ),
    };

    for arg in LONG_ARGS {
        let result = scene.ucmd().arg(arg).succeeds();
        result.stdout_contains_line(&expected_total);

        for arg2 in ["-h", "--human-readable", "--si"] {
            let result = scene.ucmd().arg(arg).arg(arg2).succeeds();
            result.stdout_contains_line(if arg2 == "--si" {
                &expected_si
            } else {
                &expected_human
            });
        }
    }
}

#[test]
#[cfg(not(feature = "selinux"))]
// Disabled on the SELinux runner for now
fn test_ls_long_formats() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("test-long-formats"));

    // Zero or one "." for indicating a file with security context

    // Regex for three names, so all of author, group and owner
    let re_three = Regex::new(r"[xrw-]{9}[.+]? \d ([-0-9_a-z.A-Z]+ ){3}0").unwrap();

    #[cfg(unix)]
    let re_three_num = Regex::new(r"[xrw-]{9}[.+]? \d (\d+ ){3}0").unwrap();

    // Regex for two names, either:
    // - group and owner
    // - author and owner
    // - author and group
    let re_two = Regex::new(r"[xrw-]{9}[.+]? \d ([-0-9_a-z.A-Z]+ ){2}0").unwrap();

    #[cfg(unix)]
    let re_two_num = Regex::new(r"[xrw-]{9}[.+]? \d (\d+ ){2}0").unwrap();

    // Regex for one name: author, group or owner
    let re_one = Regex::new(r"[xrw-]{9}[.+]? \d [-0-9_a-z.A-Z]+ 0").unwrap();

    #[cfg(unix)]
    let re_one_num = Regex::new(r"[xrw-]{9}[.+]? \d \d+ 0").unwrap();

    // Regex for no names
    let re_zero = Regex::new(r"[xrw-]{9}[.+]? \d 0").unwrap();

    scene
        .ucmd()
        .arg("-l")
        .arg("--author")
        .arg("test-long-formats")
        .succeeds()
        .stdout_matches(&re_three);

    scene
        .ucmd()
        .arg("-l1")
        .arg("--author")
        .arg("test-long-formats")
        .succeeds()
        .stdout_matches(&re_three);

    #[cfg(unix)]
    {
        scene
            .ucmd()
            .arg("-n")
            .arg("--author")
            .arg("test-long-formats")
            .succeeds()
            .stdout_matches(&re_three_num);
    }

    for arg in [
        "-l",                     // only group and owner
        "-g --author",            // only author and group
        "-o --author",            // only author and owner
        "-lG --author",           // only author and owner
        "-l --no-group --author", // only author and owner
    ] {
        scene
            .ucmd()
            .args(&arg.split(' ').collect::<Vec<_>>())
            .arg("test-long-formats")
            .succeeds()
            .stdout_matches(&re_two);

        #[cfg(unix)]
        {
            scene
                .ucmd()
                .arg("-n")
                .args(&arg.split(' ').collect::<Vec<_>>())
                .arg("test-long-formats")
                .succeeds()
                .stdout_matches(&re_two_num);
        }
    }

    for arg in [
        "-g",            // only group
        "-gl",           // only group
        "-o",            // only owner
        "-ol",           // only owner
        "-oG",           // only owner
        "-lG",           // only owner
        "-l --no-group", // only owner
        "-gG --author",  // only author
    ] {
        scene
            .ucmd()
            .args(&arg.split(' ').collect::<Vec<_>>())
            .arg("test-long-formats")
            .succeeds()
            .stdout_matches(&re_one);

        #[cfg(unix)]
        {
            scene
                .ucmd()
                .arg("-n")
                .args(&arg.split(' ').collect::<Vec<_>>())
                .arg("test-long-formats")
                .succeeds()
                .stdout_matches(&re_one_num);
        }
    }

    for arg in [
        "-og",
        "-ogl",
        "-lgo",
        "-gG",
        "-g --no-group",
        "-og --no-group",
        "-og --format=long",
        "-ogCl",
        "-og --format=vertical -l",
        "-og1",
        "-og1l",
    ] {
        scene
            .ucmd()
            .args(&arg.split(' ').collect::<Vec<_>>())
            .arg("test-long-formats")
            .succeeds()
            .stdout_matches(&re_zero);

        #[cfg(unix)]
        {
            scene
                .ucmd()
                .arg("-n")
                .args(&arg.split(' ').collect::<Vec<_>>())
                .arg("test-long-formats")
                .succeeds()
                .stdout_matches(&re_zero);
        }
    }
}

#[test]
fn test_ls_oneline() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("test-oneline-1"));
    at.touch(at.plus("test-oneline-2"));

    // Bit of a weird situation: in the tests oneline and columns have the same output,
    // except on Windows.
    for option in ["-1", "--format=single-column"] {
        scene
            .ucmd()
            .arg(option)
            .succeeds()
            .stdout_only("test-oneline-1\ntest-oneline-2\n");
    }
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_deref() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let path_regexp = r"(.*)test-long.link -> (.*)test-long(.*)";
    let re = Regex::new(path_regexp).unwrap();

    at.touch(at.plus("test-long"));
    at.symlink_file("test-long", "test-long.link");
    assert!(at.is_symlink("test-long.link"));

    let result = scene
        .ucmd()
        .arg("-l")
        .arg("--color=never")
        .arg("test-long")
        .arg("test-long.link")
        .succeeds();
    assert!(re.is_match(result.stdout_str().trim()));

    let result = scene
        .ucmd()
        .arg("-l")
        .arg("--color=neve") // spell-checker:disable-line
        .arg("test-long")
        .arg("test-long.link")
        .succeeds();
    assert!(re.is_match(result.stdout_str().trim()));

    let result = scene
        .ucmd()
        .arg("-l")
        .arg("--color=n")
        .arg("test-long")
        .arg("test-long.link")
        .succeeds();
    assert!(re.is_match(result.stdout_str().trim()));

    let result = scene
        .ucmd()
        .arg("-L")
        .arg("--color=never")
        .arg("test-long")
        .arg("test-long.link")
        .succeeds();
    assert!(!re.is_match(result.stdout_str().trim()));
}

#[test]
fn test_ls_group_directories_first() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let mut filenames = ["file1", "file2", "anotherFile", "abc", "xxx", "zzz"];
    for filename in filenames {
        at.touch(filename);
    }
    filenames.sort_unstable();

    for (i, name) in filenames.iter().enumerate() {
        at.write_bytes(name, "a".repeat(i).as_bytes());
    }

    let dirnames = ["aaa", "bbb", "ccc", "yyy"];
    for dirname in dirnames {
        at.mkdir(dirname);
    }

    let dots = [".", ".."];

    let result = scene
        .ucmd()
        .arg("-1a")
        .arg("--group-directories-first")
        .succeeds();
    assert_eq!(
        result.stdout_str().lines().collect::<Vec<_>>(),
        dots.into_iter()
            .chain(dirnames.into_iter())
            .chain(filenames.into_iter())
            .collect::<Vec<_>>(),
    );

    let result = scene
        .ucmd()
        .arg("-1")
        .arg("--group-directories-first")
        .arg("--sort=size")
        .succeeds();
    assert_eq!(
        result.stdout_str().lines().collect::<Vec<_>>(),
        dirnames
            .into_iter()
            .chain(filenames.into_iter().rev())
            .collect::<Vec<_>>()
    );

    let result = scene
        .ucmd()
        .arg("-1ar")
        .arg("--group-directories-first")
        .succeeds();
    assert_eq!(
        result.stdout_str().lines().collect::<Vec<_>>(),
        dirnames
            .into_iter()
            .rev()
            .chain(dots.into_iter().rev())
            .chain(filenames.into_iter().rev())
            .collect::<Vec<_>>(),
    );

    let result = scene
        .ucmd()
        .arg("-1aU")
        .arg("--group-directories-first")
        .succeeds();
    let result2 = scene.ucmd().arg("-1aU").succeeds();
    assert_eq!(result.stdout_str(), result2.stdout_str());
}
#[test]
fn test_ls_sort_none() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("test-3");
    at.touch("test-1");
    at.touch("test-2");

    // Order is not specified so we just check that it doesn't
    // give any errors.
    scene.ucmd().arg("--sort=none").succeeds();
    scene.ucmd().arg("--sort=non").succeeds();
    scene.ucmd().arg("--sort=no").succeeds();
    // scene.ucmd().arg("--sort=n").succeeds();
    // We refuse to accept "--sort=n", since this is too confusable with "--sort=name", which is our own extension.
    scene.ucmd().arg("-U").succeeds();
}

#[test]
fn test_ls_sort_none_ignores_reverse() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("b");
    at.touch("a");
    at.touch("c");

    for args in [["-U", "-r"], ["-r", "--sort=none"], ["-f", "-r"]] {
        scene
            .ucmd()
            .arg("-1")
            .args(&args)
            .args(&["b", "a", "c"])
            .succeeds()
            .stdout_only("b\na\nc\n");
    }
}

#[test]
fn test_ls_sort_name() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("test-3");
    at.touch("test-1");
    at.touch("test-2");

    scene
        .ucmd()
        .arg("--sort=name")
        .succeeds()
        .stdout_is("test-1\ntest-2\ntest-3\n");
    scene
        .ucmd()
        .arg("--sort=nam")
        .succeeds()
        .stdout_is("test-1\ntest-2\ntest-3\n");
    scene
        .ucmd()
        .arg("--sort=na")
        .succeeds()
        .stdout_is("test-1\ntest-2\ntest-3\n");

    let scene_dot = TestScenario::new(util_name!());
    let at = &scene_dot.fixtures;
    at.touch(".a");
    at.touch("a");
    at.touch(".b");
    at.touch("b");

    scene_dot
        .ucmd()
        .arg("--sort=name")
        .arg("-A")
        .succeeds()
        .stdout_is(".a\n.b\na\nb\n");
}

// https://github.com/uutils/coreutils/issues/11831
// In a UTF-8 locale, GNU ls places "." and ".." before names starting with
// punctuation such as '#' due to locale-aware collation.
#[test]
fn test_ls_sort_dot_first_utf8_locale() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("#asdf");
    at.touch("bar");
    at.touch("foo");

    scene
        .ucmd()
        .env("LANG", "en_US.UTF-8")
        .env("LC_ALL", "en_US.UTF-8")
        .arg("-1a")
        .succeeds()
        .stdout_is(".\n..\n#asdf\nbar\nfoo\n");
}

#[test]
fn test_ls_sort_width() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("aaaaa");
    at.touch("bbb");
    at.touch("cccc");
    at.touch("eee");
    at.touch("d");
    at.touch("fffff");
    at.touch("abc");
    at.touch("zz");
    at.touch("bcdef");

    scene
        .ucmd()
        .arg("--sort=width")
        .succeeds()
        .stdout_is("d\nzz\nabc\nbbb\neee\ncccc\naaaaa\nbcdef\nfffff\n");
    scene
        .ucmd()
        .arg("--sort=widt") // spell-checker:disable-line
        .succeeds()
        .stdout_is("d\nzz\nabc\nbbb\neee\ncccc\naaaaa\nbcdef\nfffff\n");
    scene
        .ucmd()
        .arg("--sort=w")
        .succeeds()
        .stdout_is("d\nzz\nabc\nbbb\neee\ncccc\naaaaa\nbcdef\nfffff\n");
}

#[test]
fn test_ls_order_size() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("test-1");
    at.append("test-1", "1");

    at.touch("test-2");
    at.append("test-2", "22");
    at.touch("test-3");
    at.append("test-3", "333");
    at.touch("test-4");
    at.append("test-4", "4444");

    scene.ucmd().arg("-al").succeeds();

    let result = scene.ucmd().arg("-S").succeeds();
    result.stdout_only("test-4\ntest-3\ntest-2\ntest-1\n");

    let result = scene.ucmd().arg("-S").arg("-r").succeeds();
    result.stdout_only("test-1\ntest-2\ntest-3\ntest-4\n");

    let result = scene.ucmd().arg("--sort=size").succeeds();
    result.stdout_only("test-4\ntest-3\ntest-2\ntest-1\n");

    let result = scene.ucmd().arg("--sort=siz").succeeds();
    result.stdout_only("test-4\ntest-3\ntest-2\ntest-1\n");

    let result = scene.ucmd().arg("--sort=s").succeeds();
    result.stdout_only("test-4\ntest-3\ntest-2\ntest-1\n");

    let result = scene.ucmd().arg("--sort=size").arg("-r").succeeds();
    result.stdout_only("test-1\ntest-2\ntest-3\ntest-4\n");
}

#[test]
fn test_ls_long_ctime() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("test-long-ctime-1");

    for arg in ["-c", "--time=ctime", "--time=status"] {
        let result = scene.ucmd().arg("-l").arg(arg).succeeds();

        // Should show the time on Unix, but question marks on Windows and
        // under WASI, where `MetadataExt::ctime` is unavailable.
        #[cfg(all(unix, not(wasi_runner)))]
        result.stdout_contains(":");
        #[cfg(any(not(unix), wasi_runner))]
        result.stdout_contains("???");
    }
}

#[test]
#[ignore = "requires filesystem support for distinct file creation times"]
fn test_ls_order_birthtime() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // sync_all does not advance the filesystem clock. A tie would exercise
    // the name tiebreaker instead of ordering by birth time.
    let first = at.make_file("test-birthtime-1");
    sleep(Duration::from_millis(100));
    let second = at.make_file("test-birthtime-2");
    let earlier = first.metadata().unwrap().created().unwrap();
    let later = second.metadata().unwrap().created().unwrap();
    assert!(later > earlier, "fixture needs distinct birth times");
    // Make modification time disagree with birth time.
    first.set_modified(later + Duration::from_secs(60)).unwrap();
    at.open("test-birthtime-1");

    let result = scene.ucmd().arg("--time=birth").arg("-t").succeeds();

    #[cfg(not(windows))]
    assert_eq!(result.stdout_str(), "test-birthtime-2\ntest-birthtime-1\n");
    #[cfg(windows)]
    assert_eq!(result.stdout_str(), "test-birthtime-2  test-birthtime-1\n");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_ls_time_styles() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    // Create a recent and old (<6 months) file, as format can be different.
    at.touch("test");
    let f3 = at.make_file("test-old");
    f3.set_modified(SystemTime::now() - Duration::from_secs(3600 * 24 * 365))
        .unwrap();

    let re_full_recent = Regex::new(
        r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d* (\+|\-)\d{4} test\n",
    )
    .unwrap();
    let re_long_recent =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}-\d{2}-\d{2} \d{2}:\d{2} test\n").unwrap();
    let re_iso_recent =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{2}-\d{2} \d{2}:\d{2} test\n").unwrap();
    let re_locale_recent =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* [A-Z][a-z]{2} ( |\d)\d \d{2}:\d{2} test\n")
            .unwrap();
    let re_full_old = Regex::new(
            r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d* (\+|\-)\d{4} test-old\n",
        )
        .unwrap();
    let re_long_old =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}-\d{2}-\d{2} \d{2}:\d{2} test-old\n")
            .unwrap();
    let re_iso_old =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}-\d{2}-\d{2}  test-old\n").unwrap();
    let re_locale_old =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* [A-Z][a-z]{2} ( |\d)\d  \d{4} test-old\n")
            .unwrap();

    //full-iso
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=full-iso")
        .succeeds()
        .stdout_matches(&re_full_recent)
        .stdout_matches(&re_full_old);
    //long-iso
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=long-iso")
        .succeeds()
        .stdout_matches(&re_long_recent)
        .stdout_matches(&re_long_old);
    //iso
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=iso")
        .succeeds()
        .stdout_matches(&re_iso_recent)
        .stdout_matches(&re_iso_old);
    //locale
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=locale")
        .succeeds()
        .stdout_matches(&re_locale_recent)
        .stdout_matches(&re_locale_old);

    //posix-full-iso
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=posix-full-iso")
        .succeeds()
        .stdout_matches(&re_full_recent)
        .stdout_matches(&re_full_old);
    //posix-long-iso
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=posix-long-iso")
        .succeeds()
        .stdout_matches(&re_long_recent)
        .stdout_matches(&re_long_old);
    //posix-iso
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=posix-iso")
        .succeeds()
        .stdout_matches(&re_iso_recent)
        .stdout_matches(&re_iso_old);

    //posix-* with LC_TIME/LC_ALL=POSIX is equivalent to locale
    scene
        .ucmd()
        .env("LC_TIME", "POSIX")
        .arg("-l")
        .arg("--time-style=posix-full-iso")
        .succeeds()
        .stdout_matches(&re_locale_recent)
        .stdout_matches(&re_locale_old);
    scene
        .ucmd()
        .env("LC_ALL", "POSIX")
        .arg("-l")
        .arg("--time-style=posix-iso")
        .succeeds()
        .stdout_matches(&re_locale_recent)
        .stdout_matches(&re_locale_old);

    //+FORMAT
    let re_custom_format_recent =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}__\d{2} test\n").unwrap();
    let re_custom_format_old =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}__\d{2} test-old\n").unwrap();
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=+%Y__%M")
        .succeeds()
        .stdout_matches(&re_custom_format_recent)
        .stdout_matches(&re_custom_format_old);

    //+FORMAT_OLD\nFORMAT_RECENT: FORMAT1 applies to old files, FORMAT2 to recent files.
    let re_custom_format_recent_2 =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}--\d{2} test\n").unwrap();
    let re_custom_format_old =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}__\d{2} test-old\n").unwrap();
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=+%Y__%M\n%Y--%M")
        .succeeds()
        .stdout_matches(&re_custom_format_recent_2)
        .stdout_matches(&re_custom_format_old);

    // Empty halves must preserve the order in both --time-style and TIME_STYLE.
    for (style, expected_recent, expected_old) in [("+\nNEW", "NEW", ""), ("+OLD\n", "", "OLD")] {
        let re_recent = Regex::new(&format!(
            r"[a-z-]* \d* [\w.]* [\w.]* \d* {expected_recent} test\n"
        ))
        .unwrap();
        let re_old = Regex::new(&format!(
            r"[a-z-]* \d* [\w.]* [\w.]* \d* {expected_old} test-old\n"
        ))
        .unwrap();
        scene
            .ucmd()
            .args(&["-l", "--time-style", style])
            .succeeds()
            .stdout_matches(&re_recent)
            .stdout_matches(&re_old);
        scene
            .ucmd()
            .env("TIME_STYLE", style)
            .arg("-l")
            .succeeds()
            .stdout_matches(&re_recent)
            .stdout_matches(&re_old);
    }

    // Also fails due to not having full clap support for time_styles
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=invalid")
        .fails_with_code(2);

    // Cannot have 2 new lines in custom format
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=+%Y__%M\n%Y--%M\n")
        .fails_with_code(2);

    //Overwrite options tests
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=long-iso")
        .arg("--time-style=iso")
        .succeeds()
        .stdout_matches(&re_iso_recent);
    scene
        .ucmd()
        .arg("--time-style=iso")
        .arg("--full-time")
        .succeeds()
        .stdout_matches(&re_full_recent);
    scene
        .ucmd()
        .arg("--full-time")
        .arg("--time-style=iso")
        .succeeds()
        .stdout_matches(&re_iso_recent);

    scene
        .ucmd()
        .arg("--full-time")
        .arg("--time-style=iso")
        .arg("--full-time")
        .succeeds()
        .stdout_matches(&re_full_recent);

    scene
        .ucmd()
        .arg("--full-time")
        .arg("-x")
        .arg("-l")
        .succeeds()
        .stdout_matches(&re_full_recent);

    scene
        .ucmd()
        .arg("--full-time")
        .arg("-x")
        .succeeds()
        .stdout_is("test  test-old\n");

    // Time style can also be setup from environment
    scene
        .ucmd()
        .env("TIME_STYLE", "full-iso")
        .arg("-l")
        .succeeds()
        .stdout_matches(&re_full_recent);

    // ... but option takes precedence
    scene
        .ucmd()
        .env("TIME_STYLE", "full-iso")
        .arg("-l")
        .arg("--time-style=long-iso")
        .succeeds()
        .stdout_matches(&re_long_recent);
}

#[test]
fn test_ls_time_recent_future() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let f = at.make_file("test");

    let re_iso_recent =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{2}-\d{2} \d{2}:\d{2} test\n").unwrap();
    let re_iso_old =
        Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* \d{4}-\d{2}-\d{2}  test\n").unwrap();

    // `test` has just been created, so it's recent
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=iso")
        .succeeds()
        .stdout_matches(&re_iso_recent);

    // 100 days ago is still recent (<0.5 years)
    f.set_modified(SystemTime::now() - Duration::from_secs(3600 * 24 * 100))
        .unwrap();
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=iso")
        .succeeds()
        .stdout_matches(&re_iso_recent);

    // 200 days ago is not recent
    f.set_modified(SystemTime::now() - Duration::from_secs(3600 * 24 * 200))
        .unwrap();
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=iso")
        .succeeds()
        .stdout_matches(&re_iso_old);

    // A timestamp in the future (even just a minute), is not considered "recent"
    f.set_modified(SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=iso")
        .succeeds()
        .stdout_matches(&re_iso_old);

    // A two-line format assigns FORMAT1 to old files and FORMAT2 to recent files.
    //+FORMAT_OLD\nFORMAT_RECENT
    f.set_modified(SystemTime::now()).unwrap();
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=+OLD\nRECENT")
        .succeeds()
        .stdout_contains("RECENT");

    // Old file
    f.set_modified(SystemTime::now() - Duration::from_secs(3600 * 24 * 200))
        .unwrap();
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=+OLD\nRECENT")
        .succeeds()
        .stdout_contains("OLD");

    // The single format is used for all files when no second one is provided.
    scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=+RECENT")
        .succeeds()
        .stdout_contains("RECENT");
}

#[test]
fn test_ls_order_time_breaks_ties_by_name() {
    // Every other sort in this utility falls back on the name, and GNU ls does
    // the same for -t. Without the fallback, entries sharing a timestamp come
    // out in whatever order the directory happened to be read in.
    use filetime::{FileTime, set_file_times};

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let names = ["zulu", "alpha", "Mike", "bravo"];
    for name in names {
        at.touch(name);
        at.append(name, "x");
    }
    let same = FileTime::from_unix_time(1_700_000_000, 0);
    for name in names {
        set_file_times(at.plus(name), same, same).unwrap();
    }

    scene
        .ucmd()
        .env("LC_ALL", "C")
        .arg("-t")
        .succeeds()
        .stdout_only("Mike\nalpha\nbravo\nzulu\n");

    scene
        .ucmd()
        .env("LC_ALL", "C")
        .arg("-tr")
        .succeeds()
        .stdout_only("zulu\nbravo\nalpha\nMike\n");

    // The tie is broken with the same order the name sort uses, so a UTF-8
    // locale puts `alpha` before `Mike` where the C locale does the reverse.
    #[cfg(unix)]
    {
        use uutests::util::is_locale_available;
        let locale = "en_US.UTF-8";
        if is_locale_available(locale) {
            scene
                .ucmd()
                .env("LC_ALL", locale)
                .arg("-t")
                .succeeds()
                .stdout_only("alpha\nbravo\nMike\nzulu\n");
        }
    }
}

#[uutests::wasi_ignore(HostSystemStateDiffers)]
#[test]
fn test_ls_order_time() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("test-1");
    at.append("test-1", "1");
    sleep(Duration::from_millis(100));
    at.touch("test-2");
    at.append("test-2", "22");

    sleep(Duration::from_millis(100));
    at.touch("test-3");
    at.append("test-3", "333");
    sleep(Duration::from_millis(100));
    at.touch("test-4");
    at.append("test-4", "4444");
    sleep(Duration::from_millis(100));

    // Read test-3, only changing access time
    at.read("test-3");

    // Set permissions of test-2, only changing ctime
    std::fs::set_permissions(at.plus("test-2"), at.metadata("test-2").permissions()).unwrap();

    scene.ucmd().arg("-al").succeeds();

    // ctime was changed at write, so the order is 4 3 2 1
    let result = scene.ucmd().arg("-t").succeeds();
    result.stdout_only("test-4\ntest-3\ntest-2\ntest-1\n");

    let result = scene.ucmd().arg("--sort=time").succeeds();
    result.stdout_only("test-4\ntest-3\ntest-2\ntest-1\n");

    let result = scene.ucmd().arg("-tr").succeeds();
    result.stdout_only("test-1\ntest-2\ntest-3\ntest-4\n");

    let result = scene.ucmd().arg("--sort=time").arg("-r").succeeds();
    result.stdout_only("test-1\ntest-2\ntest-3\ntest-4\n");

    // Long format selects the displayed time without enabling time sorting.
    let name_order = Regex::new(r"(?s)test-1\n.*test-2\n.*test-3\n.*test-4\n").unwrap();
    for (time, format) in itertools::iproduct!(["-u", "-c"], ["-g", "--format=long", "--dired"]) {
        scene
            .ucmd()
            .args(&[time, format])
            .succeeds()
            .stdout_matches(&name_order);
    }

    let args: [&[&str]; 10] = [
        &["-t", "-u"],
        &["-u"], //-t is optional: when -l is not set -u/--time controls sorting
        &["-t", "--time=atime"],
        &["--time=atime"],
        &["--time=atim"], // spell-checker:disable-line
        &["--time=a"],
        &["-t", "--time=access"],
        &["--time=access"],
        &["-t", "--time=use"],
        &["--time=use"],
    ];
    // 3 was accessed last in the read
    // So the order should be 2 3 4 1
    for args in args {
        let result = scene.ucmd().args(args).succeeds();
        at.open("test-3").metadata().unwrap().accessed().unwrap();
        at.open("test-4").metadata().unwrap().accessed().unwrap();

        // It seems to be dependent on the platform whether the access time is actually set
        #[cfg(unix)]
        {
            let expected = unwrap_or_return!(expected_result(&scene, args));
            at.open("test-3").metadata().unwrap().accessed().unwrap();
            at.open("test-4").metadata().unwrap().accessed().unwrap();

            result.stdout_only(expected.stdout_str());
        }
        #[cfg(windows)]
        result.stdout_only("test-4\ntest-3\ntest-2\ntest-1\n");
    }

    // test-2 had the last ctime change when the permissions were set
    // So the order should be 2 4 3 1
    #[cfg(unix)]
    {
        let result = scene.ucmd().arg("-tc").succeeds();
        result.stdout_only("test-2\ntest-4\ntest-3\ntest-1\n");

        // When -l is not set, -c also controls sorting
        let result = scene.ucmd().arg("-c").succeeds();
        result.stdout_only("test-2\ntest-4\ntest-3\ntest-1\n");
    }
}

#[test]
fn test_ls_order_mtime() {
    use std::time::SystemTime;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let f3 = at.make_file("test-3");
    f3.set_modified(SystemTime::now()).unwrap();
    let f4 = at.make_file("test-4");
    f4.set_modified(SystemTime::now()).unwrap();
    let f1 = at.make_file("test-1");
    f1.set_modified(SystemTime::now()).unwrap();
    let f2 = at.make_file("test-2");
    f2.set_modified(SystemTime::now()).unwrap();

    let result = scene.ucmd().arg("-t").arg("--time=mtime").succeeds();
    result.stdout_only("test-2\ntest-1\ntest-4\ntest-3\n");
    f3.set_modified(SystemTime::now()).unwrap();

    f4.set_modified(SystemTime::now()).unwrap();
    let result = scene.ucmd().arg("-t").arg("--time=mtime").succeeds();
    result.stdout_only("test-4\ntest-3\ntest-2\ntest-1\n");
}

#[test]
fn test_ls_non_existing() {
    new_ucmd!().arg("doesntexist").fails();
}

#[test]
fn test_ls_files_dirs() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("a");
    at.mkdir("a/b");
    at.mkdir("a/b/c");
    at.mkdir("z");
    at.touch(at.plus("a/a"));
    at.touch(at.plus("a/b/b"));

    scene.ucmd().arg("a").succeeds();
    scene.ucmd().arg("a/a").succeeds();
    scene.ucmd().arg("a").arg("z").succeeds();

    // Doesn't exist
    scene
        .ucmd()
        .arg("doesntexist")
        .fails()
        .stderr_contains("'doesntexist': No such file or directory");

    // One exists, the other doesn't
    scene
        .ucmd()
        .arg("a")
        .arg("doesntexist")
        .fails()
        .stderr_contains("'doesntexist': No such file or directory")
        .stdout_contains("a:");
}

#[test]
fn test_ls_recursive() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("a");
    at.mkdir("a/b");
    at.mkdir("a/b/c");
    at.mkdir("z");
    at.touch(at.plus("a/a"));
    at.touch(at.plus("a/b/b"));

    scene.ucmd().arg("a").succeeds();
    scene.ucmd().arg("a/a").succeeds();
    scene
        .ucmd()
        .arg("z")
        .arg("-R")
        .succeeds()
        .stdout_contains("z:");
    let result = scene
        .ucmd()
        .arg("--color=never")
        .arg("-R")
        .arg("a")
        .arg("z")
        .succeeds();

    #[cfg(not(windows))]
    result.stdout_contains("a/b:\nb");
    #[cfg(windows)]
    result.stdout_contains("a\\b:\nb");
}

#[test]
fn test_ls_recursive_1() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("x");
    at.mkdir("y");
    at.mkdir("a");
    at.mkdir("b");
    at.mkdir("c");
    at.mkdir("a/1");
    at.mkdir("a/2");
    at.mkdir("a/3");
    at.touch("f");
    at.touch("a/1/I");
    at.touch("a/1/II");
    #[cfg(unix)]
    let out = "a:\n1\n2\n3\n\na/1:\nI\nII\n\na/2:\n\na/3:\n\nb:\n\nc:\n";
    #[cfg(windows)]
    let out = "a:\n1\n2\n3\n\na\\1:\nI\nII\n\na\\2:\n\na\\3:\n\nb:\n\nc:\n";
    scene
        .ucmd()
        .arg("-R1")
        .arg("a")
        .arg("b")
        .arg("c")
        .succeeds()
        .stdout_is(out);
}

#[test]
fn test_ls_recursive_all_with_version_sort_does_not_walk_up() {
    // Regression test for https://github.com/uutils/coreutils/issues/13501:
    // combining `-a` (show `.`/`..`) with `-R` (recursive) and `-v`
    // (version/natural sort) used to make `ls` recurse into the listed
    // `.`/`..` entries themselves, walking all the way up to the
    // filesystem root instead of stopping at the leaf directories.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("a");
    at.mkdir("a/b");
    at.mkdir("a/b/c");

    #[cfg(unix)]
    let out = "a/b:\n.\n..\nc\n\na/b/c:\n.\n..\n";
    #[cfg(windows)]
    let out = "a/b:\n.\n..\nc\n\na/b\\c:\n.\n..\n";
    scene
        .ucmd()
        .arg("-aRv")
        .arg("a/b")
        .succeeds()
        .stdout_is(out);
}

/// The quoting module regroups tests that check the behavior of ls when
/// quoting and escaping special characters with different quoting styles.
#[cfg(unix)]
mod quoting {
    use super::TestScenario;
    use rstest::rstest;
    use uutests::at_and_ucmd;
    use uutests::util::is_locale_available;
    use uutests::util_name;

    /// Create a directory with "dirname", then for each check, assert that the
    /// output is correct.
    fn check_quoting_dirname(dirname: &str, checks: &[(&str, &str, &str)], extra_args: &[&str]) {
        for (qt_style, regular_mode, dir_mode) in checks {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.mkdir(dirname);

            let expected = format!(
                "{}:\n{regular_mode}\n\n{dir_mode}:\n",
                match *qt_style {
                    "shell-always" | "shell-escape-always" => "'.'",
                    "c" => "\".\"",
                    _ => ".",
                },
            );

            scene
                .ucmd()
                .arg("-R")
                .arg(format!("--quoting-style={qt_style}"))
                .args(extra_args)
                .succeeds()
                .stdout_is(expected);
        }
    }

    #[test]
    fn test_ls_quoting_simple() {
        check_quoting_dirname(
            // Control case
            "dirname",
            &[
                ("literal", "dirname", "./dirname"),
                ("shell", "dirname", "./dirname"),
                ("shell-always", "'dirname'", "'./dirname'"),
                ("shell-escape", "dirname", "./dirname"),
                ("shell-escape-always", "'dirname'", "'./dirname'"),
                ("c", "\"dirname\"", "\"./dirname\""),
                ("escape", "dirname", "./dirname"),
            ],
            &[],
        );
    }

    // Regression test for GNU tests/ls/quoting-utf8.sh: in a UTF-8 locale the
    // locale/clocale quoting styles use Unicode quotation marks U+2018/U+2019
    // and must not escape embedded apostrophes or double quotes; in the C
    // locale they fall back to ASCII single/double quotes.
    #[uutests::wasi_ignore(NoLocaleData)]
    #[test]
    fn test_ls_quoting_locale_utf8() {
        if !is_locale_available("en_US.UTF-8") {
            return;
        }

        let lq = "\u{2018}";
        let rq = "\u{2019}";

        for style in ["locale", "clocale"] {
            let (at, mut ucmd) = at_and_ucmd!();
            at.touch("hello world");
            at.touch("it's");
            at.touch("say \"hi\"");
            at.touch("tab\there");
            at.touch("nel\u{0085}here");

            let out = ucmd
                .env("LC_ALL", "en_US.UTF-8")
                .arg(format!("--quoting-style={style}"))
                .arg("-1")
                .succeeds()
                .stdout_move_str();

            assert!(
                out.contains(&format!("{lq}hello world{rq}")),
                "{style}: 'hello world' not quoted with Unicode quotes: {out:?}"
            );
            // Embedded apostrophe and double quote must stay unescaped.
            assert!(
                out.contains(&format!("{lq}it's{rq}")),
                "{style}: embedded apostrophe should not be escaped: {out:?}"
            );
            assert!(
                out.contains(&format!("{lq}say \"hi\"{rq}")),
                "{style}: embedded double quote should not be escaped: {out:?}"
            );
            // Control characters are still C-escaped.
            assert!(
                out.contains(&format!("{lq}tab\\there{rq}")),
                "{style}: tab should be escaped as \\t: {out:?}"
            );
            // Non-ASCII (C1) control characters are octal-escaped by byte.
            assert!(
                out.contains(&format!("{lq}nel\\302\\205here{rq}")),
                "{style}: U+0085 should be octal-escaped: {out:?}"
            );
        }

        // In the C locale, locale uses ASCII single quotes and clocale uses
        // ASCII double quotes.
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("hello world");
        ucmd.env("LC_ALL", "C")
            .arg("--quoting-style=locale")
            .arg("-1")
            .succeeds()
            .stdout_contains("'hello world'");

        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("hello world");
        ucmd.env("LC_ALL", "C")
            .arg("--quoting-style=clocale")
            .arg("-1")
            .succeeds()
            .stdout_contains("\"hello world\"");
    }

    // Regression test for #15810: an apostrophe next to a C1 control character
    // must not switch the shell-escape styles to double quotes.
    #[test]
    fn test_ls_quoting_c1_control_with_single_quote() {
        if !is_locale_available("en_US.UTF-8") {
            return;
        }

        for style in ["shell-escape", "shell-escape-always"] {
            let (at, mut ucmd) = at_and_ucmd!();
            at.touch("it's\u{9b}here");

            ucmd.env("LC_ALL", "en_US.UTF-8")
                .arg(format!("--quoting-style={style}"))
                .succeeds()
                .stdout_only("'it'\\''s'$'\\302\\233''here'\n");
        }
    }

    // U+2028 and U+2029 split lines like control characters do, so -b escapes
    // them and -q hides them, as GNU does.
    #[rstest]
    #[case::line_separator("x\u{2028}y", "x\\342\\200\\250y")]
    #[case::paragraph_separator("x\u{2029}y", "x\\342\\200\\251y")]
    fn test_ls_quoting_line_separators_utf8(#[case] name: &str, #[case] escaped: &str) {
        if !is_locale_available("en_US.UTF-8") {
            return;
        }

        let (at, mut ucmd) = at_and_ucmd!();
        at.touch(name);
        ucmd.env("LC_ALL", "en_US.UTF-8")
            .args(&["-b", "-1"])
            .succeeds()
            .stdout_is(format!("{escaped}\n"));

        let (at, mut ucmd) = at_and_ucmd!();
        at.touch(name);
        ucmd.env("LC_ALL", "en_US.UTF-8")
            .args(&["-q", "-1"])
            .succeeds()
            .stdout_is("x?y\n");
    }

    #[test]
    fn test_ls_quoting_space() {
        check_quoting_dirname(
            // Space character
            "dir name",
            &[
                ("literal", "dir name", "./dir name"),
                ("shell", "'dir name'", "'./dir name'"),
                ("shell-always", "'dir name'", "'./dir name'"),
                ("shell-escape", "'dir name'", "'./dir name'"),
                ("shell-escape-always", "'dir name'", "'./dir name'"),
                ("c", "\"dir name\"", "\"./dir name\""),
                ("escape", "dir\\ name", "./dir name"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_dollar() {
        check_quoting_dirname(
            // Dollar character
            "dir$name",
            &[
                ("literal", "dir$name", "./dir$name"),
                ("shell", "'dir$name'", "'./dir$name'"),
                ("shell-always", "'dir$name'", "'./dir$name'"),
                ("shell-escape", "'dir$name'", "'./dir$name'"),
                ("shell-escape-always", "'dir$name'", "'./dir$name'"),
                ("c", "\"dir$name\"", "\"./dir$name\""),
                ("escape", "dir$name", "./dir$name"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_single_quote() {
        check_quoting_dirname(
            // Single quote character
            "dir'name",
            &[
                ("literal", "dir'name", "./dir'name"),
                ("shell", "\"dir'name\"", "\"./dir'name\""),
                ("shell-always", "\"dir'name\"", "\"./dir'name\""),
                ("shell-escape", "\"dir'name\"", "\"./dir'name\""),
                ("shell-escape-always", "\"dir'name\"", "\"./dir'name\""),
                ("c", "\"dir'name\"", "\"./dir'name\""),
                ("escape", "dir'name", "./dir'name"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_double_quote() {
        check_quoting_dirname(
            // Double quote character
            "dir\"name",
            &[
                ("literal", "dir\"name", "./dir\"name"),
                ("shell", "'dir\"name'", "'./dir\"name'"),
                ("shell-always", "'dir\"name'", "'./dir\"name'"),
                ("shell-escape", "'dir\"name'", "'./dir\"name'"),
                ("shell-escape-always", "'dir\"name'", "'./dir\"name'"),
                ("c", "\"dir\\\"name\"", "\"./dir\\\"name\""),
                ("escape", "dir\"name", "./dir\"name"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_colon() {
        check_quoting_dirname(
            // Colon character
            "dir:name",
            &[
                ("literal", "dir:name", "./dir:name"),
                ("shell", "dir:name", "'./dir:name'"),
                ("shell-always", "'dir:name'", "'./dir:name'"),
                ("shell-escape", "dir:name", "'./dir:name'"),
                ("shell-escape-always", "'dir:name'", "'./dir:name'"),
                ("c", "\"dir:name\"", "\"./dir\\:name\""),
                ("escape", "dir:name", "./dir\\:name"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_backslash() {
        check_quoting_dirname(
            // Backslash character
            "dir\\name",
            &[
                ("literal", "dir\\name", "./dir\\name"),
                ("shell", "'dir\\name'", "'./dir\\name'"),
                ("shell-always", "'dir\\name'", "'./dir\\name'"),
                ("shell-escape", "'dir\\name'", "'./dir\\name'"),
                ("shell-escape-always", "'dir\\name'", "'./dir\\name'"),
                ("c", "\"dir\\\\name\"", "\"./dir\\\\name\""),
                ("escape", "dir\\\\name", "./dir\\\\name"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_linefeed() {
        check_quoting_dirname(
            // Linefeed character
            "dir\nname",
            &[
                ("literal", "dir\nname", "./dir\nname"),
                ("shell", "'dir\nname'", "'./dir\nname'"),
                ("shell-always", "'dir\nname'", "'./dir\nname'"),
                ("shell-escape", "'dir'$'\\n''name'", "'./dir'$'\\n''name'"),
                (
                    "shell-escape-always",
                    "'dir'$'\\n''name'",
                    "'./dir'$'\\n''name'",
                ),
                ("c", "\"dir\\nname\"", "\"./dir\\nname\""),
                ("escape", "dir\\nname", "./dir\\nname"),
            ],
            &["--show-control-chars"],
        );

        check_quoting_dirname(
            // Linefeed character WITH hide-control-chars
            "dir\nname",
            &[
                ("literal", "dir?name", "./dir?name"),
                ("shell", "'dir?name'", "'./dir?name'"),
                ("shell-always", "'dir?name'", "'./dir?name'"),
                ("shell-escape", "'dir'$'\\n''name'", "'./dir'$'\\n''name'"),
                (
                    "shell-escape-always",
                    "'dir'$'\\n''name'",
                    "'./dir'$'\\n''name'",
                ),
                ("c", "\"dir\\nname\"", "\"./dir\\nname\""),
                ("escape", "dir\\nname", "./dir\\nname"),
            ],
            &["--hide-control-chars"],
        );
    }

    #[test]
    fn test_ls_quoting_tabulation() {
        check_quoting_dirname(
            // Tabulation character
            "dir\tname",
            &[
                ("literal", "dir\tname", "./dir\tname"),
                ("shell", "'dir\tname'", "'./dir\tname'"),
                ("shell-always", "'dir\tname'", "'./dir\tname'"),
                ("shell-escape", "'dir'$'\\t''name'", "'./dir'$'\\t''name'"),
                (
                    "shell-escape-always",
                    "'dir'$'\\t''name'",
                    "'./dir'$'\\t''name'",
                ),
                ("c", "\"dir\\tname\"", "\"./dir\\tname\""),
                ("escape", "dir\\tname", "./dir\\tname"),
            ],
            &[],
        );

        check_quoting_dirname(
            // Tabulation character
            "dir\tname",
            &[
                ("literal", "dir?name", "./dir?name"),
                ("shell", "'dir?name'", "'./dir?name'"),
                ("shell-always", "'dir?name'", "'./dir?name'"),
                ("shell-escape", "'dir'$'\\t''name'", "'./dir'$'\\t''name'"),
                (
                    "shell-escape-always",
                    "'dir'$'\\t''name'",
                    "'./dir'$'\\t''name'",
                ),
                ("c", "\"dir\\tname\"", "\"./dir\\tname\""),
                ("escape", "dir\\tname", "./dir\\tname"),
            ],
            &["--hide-control-chars"],
        );
    }

    #[test]
    fn test_ls_quoting_carriage_return() {
        check_quoting_dirname(
            // Carriage return character
            "dir\rname",
            &[
                ("literal", "dir?name", "./dir?name"),
                ("shell", "'dir?name'", "'./dir?name'"),
                ("shell-always", "'dir?name'", "'./dir?name'"),
                ("shell-escape", "'dir'$'\\r''name'", "'./dir'$'\\r''name'"),
                (
                    "shell-escape-always",
                    "'dir'$'\\r''name'",
                    "'./dir'$'\\r''name'",
                ),
                ("c", "\"dir\\rname\"", "\"./dir\\rname\""),
                ("escape", "dir\\rname", "./dir\\rname"),
            ],
            &["--hide-control-chars"],
        );
    }

    #[test]
    fn test_ls_quoting_bell() {
        check_quoting_dirname(
            // Bell character
            "dir\x07name",
            &[
                ("shell", "dir?name", "./dir?name"),
                ("shell-always", "'dir?name'", "'./dir?name'"),
                ("shell-escape", "'dir'$'\\a''name'", "'./dir'$'\\a''name'"),
                (
                    "shell-escape-always",
                    "'dir'$'\\a''name'",
                    "'./dir'$'\\a''name'",
                ),
                ("c", "\"dir\\aname\"", "\"./dir\\aname\""),
                ("escape", "dir\\aname", "./dir\\aname"),
            ],
            &["--hide-control-chars"],
        );
    }

    #[test]
    fn test_ls_quoting_backspace() {
        check_quoting_dirname(
            // Backspace character
            "dir\x08name",
            &[
                ("shell", "dir?name", "./dir?name"),
                ("shell-always", "'dir?name'", "'./dir?name'"),
                ("shell-escape", "'dir'$'\\b''name'", "'./dir'$'\\b''name'"),
                (
                    "shell-escape-always",
                    "'dir'$'\\b''name'",
                    "'./dir'$'\\b''name'",
                ),
                ("c", "\"dir\\bname\"", "\"./dir\\bname\""),
                ("escape", "dir\\bname", "./dir\\bname"),
            ],
            &["--hide-control-chars"],
        );
    }

    #[test]
    fn test_ls_quoting_vertical_tab() {
        check_quoting_dirname(
            // Vertical tab character
            "dir\x0bname",
            &[
                ("shell", "dir?name", "./dir?name"),
                ("shell-always", "'dir?name'", "'./dir?name'"),
                ("shell-escape", "'dir'$'\\v''name'", "'./dir'$'\\v''name'"),
                (
                    "shell-escape-always",
                    "'dir'$'\\v''name'",
                    "'./dir'$'\\v''name'",
                ),
                ("c", "\"dir\\vname\"", "\"./dir\\vname\""),
                ("escape", "dir\\vname", "./dir\\vname"),
            ],
            &["--hide-control-chars"],
        );
    }

    #[test]
    fn test_ls_quoting_formfeed() {
        check_quoting_dirname(
            // Form feed character
            "dir\x0cname",
            &[
                ("shell", "dir?name", "./dir?name"),
                ("shell-always", "'dir?name'", "'./dir?name'"),
                ("shell-escape", "'dir'$'\\f''name'", "'./dir'$'\\f''name'"),
                (
                    "shell-escape-always",
                    "'dir'$'\\f''name'",
                    "'./dir'$'\\f''name'",
                ),
                ("c", "\"dir\\fname\"", "\"./dir\\fname\""),
                ("escape", "dir\\fname", "./dir\\fname"),
            ],
            &["--hide-control-chars"],
        );
    }

    #[test]
    fn test_ls_quoting_open_bracket() {
        check_quoting_dirname(
            "[-open_bracket",
            &[
                ("shell", "'[-open_bracket'", "'./[-open_bracket'"),
                ("shell-always", "'[-open_bracket'", "'./[-open_bracket'"),
                ("shell-escape", "'[-open_bracket'", "'./[-open_bracket'"),
                (
                    "shell-escape-always",
                    "'[-open_bracket'",
                    "'./[-open_bracket'",
                ),
                ("c", "\"[-open_bracket\"", "\"./[-open_bracket\""),
                ("escape", "[-open_bracket", "./[-open_bracket"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_close_bracket() {
        check_quoting_dirname(
            "]-close_bracket",
            &[
                ("shell", "]-close_bracket", "./]-close_bracket"),
                ("shell-always", "']-close_bracket'", "'./]-close_bracket'"),
                ("shell-escape", "]-close_bracket", "./]-close_bracket"),
                (
                    "shell-escape-always",
                    "']-close_bracket'",
                    "'./]-close_bracket'",
                ),
                ("c", "\"]-close_bracket\"", "\"./]-close_bracket\""),
                ("escape", "]-close_bracket", "./]-close_bracket"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_open_brace() {
        check_quoting_dirname(
            "{-open_brace",
            &[
                ("shell", "{-open_brace", "./{-open_brace"),
                ("shell-always", "'{-open_brace'", "'./{-open_brace'"),
                ("shell-escape", "{-open_brace", "./{-open_brace"),
                ("shell-escape-always", "'{-open_brace'", "'./{-open_brace'"),
                ("c", "\"{-open_brace\"", "\"./{-open_brace\""),
                ("escape", "{-open_brace", "./{-open_brace"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_close_brace() {
        check_quoting_dirname(
            "}-close_brace",
            &[
                ("shell", "}-close_brace", "./}-close_brace"),
                ("shell-always", "'}-close_brace'", "'./}-close_brace'"),
                ("shell-escape", "}-close_brace", "./}-close_brace"),
                (
                    "shell-escape-always",
                    "'}-close_brace'",
                    "'./}-close_brace'",
                ),
                ("c", "\"}-close_brace\"", "\"./}-close_brace\""),
                ("escape", "}-close_brace", "./}-close_brace"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_caret() {
        check_quoting_dirname(
            "^-caret",
            &[
                ("shell", "'^-caret'", "'./^-caret'"),
                ("shell-always", "'^-caret'", "'./^-caret'"),
                ("shell-escape", "'^-caret'", "'./^-caret'"),
                ("shell-escape-always", "'^-caret'", "'./^-caret'"),
                ("c", "\"^-caret\"", "\"./^-caret\""),
                ("escape", "^-caret", "./^-caret"),
            ],
            &[],
        );
    }

    #[test]
    fn test_ls_quoting_equal() {
        check_quoting_dirname(
            "=-equal",
            &[
                ("shell", "'=-equal'", "'./=-equal'"),
                ("shell-always", "'=-equal'", "'./=-equal'"),
                ("shell-escape", "'=-equal'", "'./=-equal'"),
                ("shell-escape-always", "'=-equal'", "'./=-equal'"),
                ("c", "\"=-equal\"", "\"./=-equal\""),
                ("escape", "=-equal", "./=-equal"),
            ],
            &[],
        );
    }

    /// This test creates files with an UTF-8 encoded name and verify that it
    /// gets escaped depending on the used locale.
    #[cfg(not(any(target_vendor = "apple", windows, target_os = "openbsd")))]
    #[uutests::wasi_ignore(NoLocaleData)]
    #[test]
    fn test_locale_aware_quoting() {
        let cases: &[(&[u8], _, _, &[&str])] = &[
            (
                "😁".as_bytes(),               // == b"\xF0\x9F\x98\x81"
                "''$'\\360\\237\\230\\201'\n", // ASCII sees 4 bytes
                "😁\n",                        // UTF-8 sees an emoji
                &["--quoting-style=shell-escape"],
            ),
            (
                "€".as_bytes(),           // == b"\xE2\x82\xAC"
                "''$'\\342\\202\\254'\n", // ASCII sees 3 bytes
                "€\n",                    // UTF-8 still only 2
                &["--quoting-style=shell-escape"],
            ),
            (
                b"\xC2\x80\xC2\x81", // 2 first Unicode control characters
                "????\n",            // ASCII sees 4 bytes
                "??\n",              // UTF-8 sees only 2
                &["--quoting-style=literal", "--hide-control-char"],
            ),
            (
                b"\xC2\xC2\x81",
                "???\n", // ASCII sees 3 bytes
                "??\n",  // UTF-8 still only 2
                &["--quoting-style=literal", "--hide-control-char"],
            ),
            (
                b"\xC2\x81\xC2",
                "???\n", // ASCII sees 3 bytes
                "??\n",  // UTF-8 still only 2
                &["--quoting-style=literal", "--hide-control-char"],
            ),
        ];

        for (filename, ascii_ref, utf_8_ref, args) in cases {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;

            let filename = uucore::os_str_from_bytes(filename)
                .expect("Filename is valid Unicode supported on Linux");

            at.touch(filename);

            // When the locale does not handle UTF-8 encoding, escaping is done.
            scene
                .ucmd()
                .env("LC_ALL", "C") // Non UTF-8 locale
                .args(args)
                .succeeds()
                .stdout_only(ascii_ref);

            // When the locale has UTF-8 support, the symbol is shown as-is.
            scene
                .ucmd()
                .env("LC_ALL", "en_US.UTF-8") // UTF-8 locale
                .args(args)
                .succeeds()
                .stdout_only(utf_8_ref);
        }
    }

    #[uutests::wasi_ignore(NoLocaleData)]
    #[test]
    fn test_c_dot_utf8_renders_utf8() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let filename = "é";
        at.touch(filename);

        // C (no UTF-8): bytes 0xC3 0xA9 replaced with ??
        scene
            .ucmd()
            .env("LC_ALL", "C")
            .args(&["--quoting-style=literal", "--hide-control-chars"])
            .succeeds()
            .stdout_is("??\n");

        // C.UTF-8: multi-byte UTF-8 character rendered literally
        scene
            .ucmd()
            .env("LC_ALL", "C.UTF-8")
            .args(&["--quoting-style=literal", "--hide-control-chars"])
            .succeeds()
            .stdout_is("é\n");
    }
}

#[test]
fn test_ls_color() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let nested_dir = Path::new("a").join("nested_dir");
    at.mkdir_all(nested_dir);
    at.mkdir("z");
    let nested_file = Path::new("a").join("nested_file");
    at.touch(nested_file);
    at.touch("test-color");

    let a_with_colors = "\x1b[0m\x1b[01;34ma\x1b[0m";
    let z_with_colors = "\x1b[01;34mz\x1b[0m\n";
    let nested_dir_with_colors = "\x1b[0m\x1b[01;34mnested_dir\x1b[0m\x0anested_file"; // spell-checker:disable-line

    // Color is disabled by default
    let result = scene.ucmd().succeeds();
    assert!(!result.stdout_str().contains(a_with_colors));
    assert!(!result.stdout_str().contains(z_with_colors));

    // Color should be enabled
    for param in ["--color", "--col", "--color=always", "--col=always"] {
        let result = scene.ucmd().arg(param).succeeds();
        assert!(result.stdout_str().contains(a_with_colors));
        assert!(result.stdout_str().contains(z_with_colors));
    }

    // Color should be disabled
    let result = scene.ucmd().arg("--color=never").succeeds();
    assert!(!result.stdout_str().contains(a_with_colors));
    assert!(!result.stdout_str().contains(z_with_colors));

    // Nested dir should be shown and colored
    let result = scene.ucmd().arg("--color").arg("a").succeeds();
    assert!(result.stdout_str().contains(nested_dir_with_colors));

    // No output
    scene
        .ucmd()
        .arg("--color=never")
        .arg("z")
        .succeeds()
        .stdout_only("");

    // The colors must not mess up the grid layout
    at.touch("b");
    let result = scene
        .ucmd()
        .arg("--color")
        .arg("-w=15")
        .arg("-C")
        .succeeds();
    let expected = format!("{a_with_colors}  test-color\x0ab  {z_with_colors}");
    assert_eq!(
        result.stdout_str().escape_default().to_string(),
        expected.escape_default().to_string()
    );
    assert_eq!(result.stdout_str(), expected);
}

#[cfg(unix)]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
#[cfg(not(feature = "selinux"))]
// Disabled on the SELinux runner for now
fn test_ls_inode() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file = "test_inode";
    at.touch(file);

    let re_short = Regex::new(r" *(\d+) test_inode").unwrap();
    let re_long =
        Regex::new(r" *(\d+) [-bcdlpsDx]([r-][w-][xt-]){3}[.+]? +\d .+ test_inode").unwrap();

    let result = scene.ucmd().arg("test_inode").arg("-i").succeeds();
    assert!(re_short.is_match(result.stdout_str()));
    let inode_short = re_short
        .captures(result.stdout_str())
        .unwrap()
        .get(1)
        .unwrap()
        .as_str();

    let result = scene.ucmd().arg("test_inode").succeeds();
    assert!(!re_short.is_match(result.stdout_str()));
    assert!(!result.stdout_str().contains(inode_short));

    let result = scene.ucmd().arg("-li").arg("test_inode").succeeds();
    assert!(re_long.is_match(result.stdout_str()));
    let inode_long = re_long
        .captures(result.stdout_str())
        .unwrap()
        .get(1)
        .unwrap()
        .as_str();

    let result = scene.ucmd().arg("-l").arg("test_inode").succeeds();
    assert!(!re_long.is_match(result.stdout_str()));
    assert!(!result.stdout_str().contains(inode_long));

    assert_eq!(inode_short, inode_long);
}

#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(not(windows))]
fn test_ls_indicator_style() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Setup: Directory, Symlink, and Pipes.
    at.mkdir("directory");
    assert!(at.dir_exists("directory"));

    at.touch(at.plus("link-src"));
    at.symlink_file("link-src", "link-dest.link");
    assert!(at.is_symlink("link-dest.link"));

    at.mkfifo("named-pipe.fifo");
    assert!(at.is_fifo("named-pipe.fifo"));

    // Classify, File-Type, and Slash all contain indicators for directories.
    for opt in [
        "--indicator-style=classify",
        "--ind=classify",
        "--indicator-style=clas", // spell-checker:disable-line
        "--indicator-style=c",
        "--indicator-style=file-type",
        "--ind=file-type",
        "--indicator-style=slash",
        "--ind=slash",
        "--classify",
        "--classify=always",
        "--classify=alway",
        "--classify=al",
        "--classify=yes",
        "--classify=force",
        "--class",
        "--file-type",
        "--file",
        "-p",
    ] {
        // Verify that classify and file-type both contain indicators for symlinks.
        scene.ucmd().arg(opt).succeeds().stdout_contains("/");
    }

    // Classify, Indicator options should not contain any indicators when value is none.
    for opt in [
        "--indicator-style=none",
        "--indicator-style=n",
        "--ind=none",
        "--classify=none",
        "--classify=never",
        "--classify=non",
        "--classify=no",
        "--classify=n",
    ] {
        // Verify that there are no indicators for any of the file types.
        scene
            .ucmd()
            .arg(opt)
            .succeeds()
            .stdout_does_not_contain("/")
            .stdout_does_not_contain("@")
            .stdout_does_not_contain("|");
    }

    // Classify and File-Type all contain indicators for pipes and links.
    let options = vec!["classify", "file-type"];
    for opt in options {
        // Verify that classify and file-type both contain indicators for symlinks.
        scene
            .ucmd()
            .arg(format!("--indicator-style={opt}"))
            .succeeds()
            .stdout_contains("@")
            .stdout_contains("|");
    }

    // Test sockets. Because the canonical way of making sockets to test is with
    // TempDir, we need a separate test.
    {
        use std::os::unix::net::UnixListener;

        let dir = tempfile::Builder::new()
            .prefix("unix_socket")
            .tempdir()
            .expect("failed to create dir");
        let socket_path = dir.path().join("sock");
        let _listener = UnixListener::bind(socket_path).expect("failed to create socket");

        new_ucmd!()
            .args(&[
                PathBuf::from(dir.path().to_str().unwrap()),
                PathBuf::from("--indicator-style=classify"),
            ])
            .succeeds()
            .stdout_only("sock=\n");
    }
}

#[cfg(not(windows))]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_indicator_style_symlink_target_long() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("dir");
    assert!(at.dir_exists("dir"));

    at.symlink_dir("dir", "dir_link");
    assert!(at.is_symlink("dir_link"));

    scene
        .ucmd()
        .arg("--classify")
        .arg("-l")
        .arg("dir_link")
        .succeeds()
        .stdout_contains("dir_link -> ")
        .stdout_does_not_contain("dir_link@ -> ")
        .stdout_contains("/dir/");
}

#[test]
#[cfg(unix)]
fn test_ls_indicator_style_filetype_symlink_target_long() {
    // GNU `ls -l --file-type` does append `/` to a symlink target that resolves to a
    // directory unlike `ls -lp`
    use std::os::unix::fs::symlink;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("dir");
    assert!(at.dir_exists("dir"));

    // Use a relative-path symlink so the displayed target matches GNU output.
    symlink("dir", at.plus("dir_link")).unwrap();
    assert!(at.is_symlink("dir_link"));

    scene
        .ucmd()
        .arg("--file-type")
        .arg("-l")
        .arg("dir_link")
        .succeeds()
        .stdout_contains("dir_link -> dir/")
        .stdout_does_not_contain("dir_link/");
}

#[test]
#[cfg(unix)]
fn test_ls_indicator_style_filetype_symlink_to_executable_target_long() {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("exec_target");
    let mut perms = fs::metadata(at.plus("exec_target")).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(at.plus("exec_target"), perms).unwrap();

    symlink("exec_target", at.plus("link")).unwrap();
    assert!(at.is_symlink("link"));

    scene
        .ucmd()
        .arg("--file-type")
        .arg("-l")
        .arg("link")
        .succeeds()
        .stdout_contains("link -> exec_target")
        .stdout_does_not_contain("exec_target*");
}

#[test]
#[cfg(unix)]
fn test_ls_indicator_style_slash_symlink_target_long() {
    // GNU `ls -lp` does NOT append `/` to a symlink target that resolves to a
    // directory — the slash indicator style only applies to real directories.
    use std::os::unix::fs::symlink;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("dir");
    assert!(at.dir_exists("dir"));

    // Use a relative-path symlink so the displayed target matches GNU output.
    symlink("dir", at.plus("dir_link")).unwrap();
    assert!(at.is_symlink("dir_link"));

    scene
        .ucmd()
        .arg("-lp")
        .arg("dir_link")
        .succeeds()
        .stdout_contains("dir_link -> dir\n")
        .stdout_does_not_contain("dir_link/")
        .stdout_does_not_contain("-> dir/");
}

// Essentially the same test as above, but only test symlinks and directories,
// not pipes or sockets.
#[test]
#[cfg(not(unix))]
fn test_ls_indicator_style() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Setup: Directory, Symlink.
    at.mkdir("directory");
    assert!(at.dir_exists("directory"));

    at.touch(at.plus("link-src"));
    at.symlink_file("link-src", "link-dest.link");
    assert!(at.is_symlink("link-dest.link"));

    // Classify, File-Type, and Slash all contain indicators for directories.
    let options = vec!["classify", "file-type", "slash"];
    for opt in options {
        // Verify that classify and file-type both contain indicators for symlinks.
        scene
            .ucmd()
            .arg(format!("--indicator-style={opt}"))
            .succeeds()
            .stdout_contains("/");
    }

    // Same test as above, but with the alternate flags.
    let options = vec!["--classify", "--file-type", "-p"];
    for opt in options {
        scene.ucmd().arg(opt).succeeds().stdout_contains("/");
    }

    // Classify and File-Type all contain indicators for pipes and links.
    let options = vec!["classify", "file-type"];
    for opt in options {
        // Verify that classify and file-type both contain indicators for symlinks.
        scene
            .ucmd()
            .arg(format!("--indicator-style={opt}"))
            .succeeds()
            .stdout_contains("@");
    }
}

#[cfg(not(any(target_vendor = "apple", windows, target_os = "openbsd")))] // Truncate not available on mac or win
#[test]
fn test_ls_human_si() {
    let scene = TestScenario::new(util_name!());
    let file1 = "test_human-1";
    scene
        .cmd("truncate")
        .arg("-s")
        .arg("+1000")
        .arg(file1)
        .succeeds();

    scene
        .ucmd()
        .arg("-hl")
        .arg(file1)
        .succeeds()
        .stdout_contains(" 1000 ");

    scene
        .ucmd()
        .arg("-l")
        .arg("--si")
        .arg(file1)
        .succeeds()
        .stdout_contains(" 1.0k ");

    scene
        .cmd("truncate")
        .arg("-s")
        .arg("+1000k")
        .arg(file1)
        .succeeds();

    scene
        .ucmd()
        .arg("-hl")
        .arg(file1)
        .succeeds()
        .stdout_contains(" 1001K ");

    scene
        .ucmd()
        .arg("-l")
        .arg("--si")
        .arg(file1)
        .succeeds()
        .stdout_contains(" 1.1M ");

    let file2 = "test-human-2";
    scene
        .cmd("truncate")
        .arg("-s")
        .arg("+12300k")
        .arg(file2)
        .succeeds();

    // GNU rounds up, so we must too.
    scene
        .ucmd()
        .arg("-hl")
        .arg(file2)
        .succeeds()
        .stdout_contains(" 13M ");

    // GNU rounds up, so we must too.
    scene
        .ucmd()
        .arg("-l")
        .arg("--si")
        .arg(file2)
        .succeeds()
        .stdout_contains(" 13M ");

    let file3 = "test-human-3";
    scene
        .cmd("truncate")
        .arg("-s")
        .arg("+9999")
        .arg(file3)
        .succeeds();

    scene
        .ucmd()
        .arg("-hl")
        .arg(file3)
        .succeeds()
        .stdout_contains(" 9.8K ");

    scene
        .ucmd()
        .arg("-l")
        .arg("--si")
        .arg(file3)
        .succeeds()
        .stdout_contains(" 10k ");
}

#[cfg(windows)]
#[test]
fn test_ls_hidden_windows() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file = "hiddenWindowsFileNoDot";
    at.touch(file);
    // hide the file
    scene
        .cmd("attrib")
        .arg("+h")
        .arg("+S")
        .arg("+r")
        .arg(file)
        .succeeds();

    let result = scene.ucmd().succeeds();
    assert!(!result.stdout_str().contains(file));
    scene.ucmd().arg("-a").succeeds().stdout_contains(file);
}

#[cfg(windows)]
#[test]
fn test_ls_hidden_link_windows() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file = "visibleWindowsFileNoDot";
    at.touch(file);

    let link = "hiddenWindowsLinkNoDot";
    at.symlink_dir(file, link);
    // hide the link
    scene.cmd("attrib").arg("/l").arg("+h").arg(link).succeeds();

    scene
        .ucmd()
        .succeeds()
        .stdout_contains(file)
        .stdout_does_not_contain(link);

    scene
        .ucmd()
        .arg("-a")
        .succeeds()
        .stdout_contains(file)
        .stdout_contains(link);
}

#[cfg(windows)]
#[test]
fn test_ls_success_on_c_drv_root_windows() {
    let scene = TestScenario::new(util_name!());
    scene.ucmd().arg("C:\\").succeeds();
}

#[test]
fn test_ls_version_sort() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    for filename in [
        "a2",
        "b1",
        "b20",
        "a1.4",
        "a1.40",
        "b3",
        "b11",
        "b20b",
        "b20a",
        "a100",
        "a1.13",
        "aa",
        "a1",
        "aaa",
        "a1.00000040",
        "abab",
        "ab",
        "a01.40",
        "a001.001",
        "a01.0000001",
        "a01.001",
        "a001.01",
    ] {
        at.touch(filename);
    }

    let mut expected = vec![
        "a1",
        "a001.001",
        "a001.01",
        "a01.0000001",
        "a01.001",
        "a1.4",
        "a1.13",
        "a01.40",
        "a1.00000040",
        "a1.40",
        "a2",
        "a100",
        "aa",
        "aaa",
        "ab",
        "abab",
        "b1",
        "b3",
        "b11",
        "b20",
        "b20a",
        "b20b",
    ];

    let result = scene.ucmd().arg("-1v").succeeds();
    assert_eq!(result.stdout_str().lines().collect::<Vec<_>>(), expected);

    let result = scene.ucmd().arg("-1").arg("--sort=version").succeeds();
    assert_eq!(result.stdout_str().lines().collect::<Vec<_>>(), expected);

    let result = scene.ucmd().arg("-1").arg("--sort=v").succeeds();
    assert_eq!(result.stdout_str().lines().collect::<Vec<_>>(), expected);

    let result = scene.ucmd().arg("-a1v").succeeds();
    expected.insert(0, "..");
    expected.insert(0, ".");
    assert_eq!(result.stdout_str().lines().collect::<Vec<_>>(), expected);
}

#[test]
fn test_ls_version_sort_command_line_args() {
    // Regression test for https://github.com/uutils/coreutils/issues/14859:
    // command-line arguments sharing the same file name must be version-sorted
    // by their full path, not just by the file name.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    for dir in ["10", "18", "9.5"] {
        at.mkdir(dir);
        at.touch(format!("{dir}/file"));
    }

    scene
        .ucmd()
        .args(&["-1v", "10/file", "18/file", "9.5/file"])
        .succeeds()
        .stdout_only("9.5/file\n10/file\n18/file\n");
}

#[test]
fn test_ls_quoting_style() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("one two");
    at.touch("one");

    // It seems that windows doesn't allow \n in filenames.
    // And it also doesn't like \, of course.
    #[cfg(unix)]
    {
        at.touch("one\ntwo");
        at.touch("one\\two");

        // Default is literal, when stdout is not a TTY...
        scene
            .ucmd()
            .arg("--hide-control-chars")
            .arg("one\ntwo")
            .succeeds()
            .stdout_only("one?two\n");

        // ... Otherwise, it is shell-escape
        #[cfg(unix)]
        scene
            .ucmd()
            .arg("--hide-control-chars")
            .arg("one\ntwo")
            .terminal_simulation(true)
            .succeeds()
            .stdout_only("'one'$'\\n''two'\r\n");

        for (arg, correct) in [
            ("--quoting-style=literal", "one?two"),
            ("--quoting-style=litera", "one?two"), // spell-checker:disable-line
            ("--quoting-style=li", "one?two"),
            ("-N", "one?two"),
            ("--literal", "one?two"),
            ("--l", "one?two"),
            ("--quoting-style=c", "\"one\\ntwo\""),
            ("--quoting-style=c-", "\"one\\ntwo\""),
            ("--quoting-style=c-maybe", "\"one\\ntwo\""),
            ("-Q", "\"one\\ntwo\""),
            ("--quote-name", "\"one\\ntwo\""),
            ("--quoting-style=escape", "one\\ntwo"),
            ("--quoting-style=escap", "one\\ntwo"), // spell-checker:disable-line
            ("-b", "one\\ntwo"),
            ("--escape", "one\\ntwo"),
            ("--quoting-style=shell-escape", "'one'$'\\n''two'"),
            ("--quoting-style=shell-escape-always", "'one'$'\\n''two'"),
            ("--quoting-style=shell-escape-alway", "'one'$'\\n''two'"),
            ("--quoting-style=shell-escape-a", "'one'$'\\n''two'"),
            ("--quoting-style=shell", "'one?two'"),
            ("--quoting-style=shell-always", "'one?two'"),
            ("--quoting-style=shell-a", "'one?two'"),
        ] {
            scene
                .ucmd()
                .arg("--hide-control-chars")
                .arg(arg)
                .arg("one\ntwo")
                .succeeds()
                .stdout_only(format!("{correct}\n"));
        }

        for (arg, correct) in [
            ("--quoting-style=literal", "one\ntwo"),
            ("-N", "one\ntwo"),
            ("--literal", "one\ntwo"),
            ("--l", "one\ntwo"),
            ("--quoting-style=shell", "'one\ntwo'"),
            ("--quoting-style=shell-always", "'one\ntwo'"),
        ] {
            scene
                .ucmd()
                .arg(arg)
                .arg("--show-control-chars")
                .arg("one\ntwo")
                .succeeds()
                .stdout_only(format!("{correct}\n"));
        }

        for (arg, correct) in [
            ("--quoting-style=literal", "one\\two"),
            ("-N", "one\\two"),
            ("--quoting-style=c", "\"one\\\\two\""),
            ("--quoting-style=c-maybe", "one\\two"),
            ("-Q", "\"one\\\\two\""),
            ("--quote-name", "\"one\\\\two\""),
            ("--quoting-style=escape", "one\\\\two"),
            ("-b", "one\\\\two"),
            ("--quoting-style=shell-escape", "'one\\two'"),
            ("--quoting-style=shell-escape-always", "'one\\two'"),
            ("--quoting-style=shell", "'one\\two'"),
            ("--quoting-style=shell-always", "'one\\two'"),
        ] {
            scene
                .ucmd()
                .arg("--hide-control-chars")
                .arg(arg)
                .arg("one\\two")
                .succeeds()
                .stdout_only(format!("{correct}\n"));
        }

        // Tests for a character that forces quotation in shell-style escaping
        // after a character in a dollar expression
        at.touch("one\n&two");
        for (arg, correct) in [
            ("--quoting-style=shell-escape", "'one'$'\\n''&two'"),
            ("--quoting-style=shell-escape-always", "'one'$'\\n''&two'"),
        ] {
            scene
                .ucmd()
                .arg("--hide-control-chars")
                .arg(arg)
                .arg("one\n&two")
                .succeeds()
                .stdout_only(format!("{correct}\n"));
        }

        // Test difference between `c` and `c-maybe`
        let simple: &str = "onetwo";
        at.touch(simple);

        for (arg, correct) in [
            ("--quoting-style=c", "\"onetwo\""),
            ("--quoting-style=c-maybe", "onetwo"),
        ] {
            scene
                .ucmd()
                .arg(arg)
                .arg(simple)
                .succeeds()
                .stdout_only(format!("{correct}\n"));
        }
    }

    // No-TTY
    scene
        .ucmd()
        .arg("one two")
        .succeeds()
        .stdout_only("one two\n");

    // TTY
    #[cfg(unix)]
    scene
        .ucmd()
        .arg("one two")
        .terminal_simulation(true)
        .succeeds()
        .stdout_only("'one two'\r\n");

    for (arg, correct) in [
        ("--quoting-style=literal", "one two"),
        ("-N", "one two"),
        ("--literal", "one two"),
        ("--l", "one two"),
        ("--quoting-style=c", "\"one two\""),
        ("-Q", "\"one two\""),
        ("--quote-name", "\"one two\""),
        ("--quoting-style=escape", "one\\ two"),
        ("-b", "one\\ two"),
        ("--escape", "one\\ two"),
        ("--quoting-style=shell-escape", "'one two'"),
        ("--quoting-style=shell-escape-always", "'one two'"),
        ("--quoting-style=shell", "'one two'"),
        ("--quoting-style=shell-always", "'one two'"),
    ] {
        scene
            .ucmd()
            .arg("--hide-control-chars")
            .arg(arg)
            .arg("one two")
            .succeeds()
            .stdout_only(format!("{correct}\n"));
    }

    scene.ucmd().arg("one").succeeds().stdout_only("one\n");

    for (arg, correct) in [
        ("--quoting-style=literal", "one"),
        ("-N", "one"),
        ("--quoting-style=c", "\"one\""),
        ("-Q", "\"one\""),
        ("--quote-name", "\"one\""),
        ("--quoting-style=escape", "one"),
        ("-b", "one"),
        ("--quoting-style=shell-escape", "one"),
        ("--quoting-style=shell-escape-always", "'one'"),
        ("--quoting-style=shell", "one"),
        ("--quoting-style=shell-always", "'one'"),
    ] {
        scene
            .ucmd()
            .arg("--hide-control-chars")
            .arg(arg)
            .arg("one")
            .succeeds()
            .stdout_only(format!("{correct}\n"));
    }
}

#[test]
fn test_ls_quoting_style_env_var_default() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("foo-1"));
    at.touch(at.plus("bar-2"));

    // If no quoting style argument is provided, the QUOTING_STYLE environment variable
    // shall be used.

    let correct_c = "\"bar-2\"\n\"foo-1\"";
    scene
        .ucmd()
        .env("QUOTING_STYLE", "c")
        .succeeds()
        .stdout_only(format!("{correct_c}\n"));
}

// An unwritable stderr must not turn the QUOTING_STYLE warning into an abort:
// the diagnostic is best-effort, so a failed write is dropped and the listing
// still goes out. /dev/full is Linux-only.
#[cfg(target_os = "linux")]
#[test]
fn test_ls_invalid_quoting_style_env_var_with_unwritable_stderr() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("zeta");
    at.touch("alpha");

    let dev_full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();

    scene
        .ucmd()
        .env("QUOTING_STYLE", "not-a-style")
        .set_stderr(dev_full)
        .succeeds()
        .stdout_is("alpha\nzeta\n");
}

#[test]
fn test_ls_invalid_quoting_style_env_var_warns() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("alpha");

    scene
        .ucmd()
        .env("QUOTING_STYLE", "not-a-style")
        .arg("alpha")
        .succeeds()
        .stdout_is("alpha\n")
        .stderr_contains("ignoring invalid value of environment variable QUOTING_STYLE");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_ls_invalid_quoting_style_env_var_non_utf8() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("alpha");
    let style = uucore::os_str_from_bytes(b"\xFF")
        .expect("Only unix platforms can test non-unicode env values");

    scene
        .ucmd()
        .env("QUOTING_STYLE", style)
        .arg("alpha")
        .succeeds()
        .stdout_is("alpha\n")
        .stderr_contains("ignoring invalid value of environment variable QUOTING_STYLE");
}

#[test]
fn test_ls_quoting_style_arg_overrides_env_var() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(at.plus("foo-1"));
    at.touch(at.plus("bar-2"));

    // The quoting style given by the env variable should be
    // overridden by any escape style provided by argument.
    for (arg, correct) in [
        ("--quoting-style=literal", "foo-1"),
        ("-N", "foo-1"),
        ("--quoting-style=escape", "foo-1"),
        ("-b", "foo-1"),
        ("--quoting-style=shell-escape", "foo-1"),
        ("--quoting-style=shell-escape-always", "'foo-1'"),
        ("--quoting-style=shell", "foo-1"),
        ("--quoting-style=shell-always", "'foo-1'"),
    ] {
        scene
            .ucmd()
            .env("QUOTING_STYLE", "c")
            .arg("--hide-control-chars")
            .arg(arg)
            .arg("foo-1")
            .succeeds()
            .stdout_only(format!("{correct}\n"));
    }

    // Another loop to check for the C quoting style that is used as a default above.
    for (arg, correct) in [
        ("--quoting-style=c", "\"foo-1\""),
        ("-Q", "\"foo-1\""),
        ("--quote-name", "\"foo-1\""),
    ] {
        scene
            .ucmd()
            .env("QUOTING_STYLE", "literal")
            .arg("--hide-control-chars")
            .arg(arg)
            .arg("foo-1")
            .succeeds()
            .stdout_only(format!("{correct}\n"));
    }
}

#[test]
fn test_ls_quoting_and_color() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("one two");

    // No-TTY
    scene
        .ucmd()
        .arg("--color")
        .arg("one two")
        .succeeds()
        .stdout_only("one two\n");

    // TTY
    #[cfg(unix)]
    scene
        .ucmd()
        .arg("--color")
        .arg("one two")
        .terminal_simulation(true)
        .succeeds()
        .stdout_only("'one two'\r\n");
}

/// This test makes sure that the c-maybe quoting style behaves as expected
/// when the name has a comma in it and -m is passed.
#[test]
fn test_ls_quoting_style_c_maybe_comma() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("a_file");
    at.touch("b,file");

    // Comma is explicitly quoted when in -m mode
    // and there's a comma in the name

    let cases: &[(&[&str], &str)] = &[
        (&["--quoting-style=c-maybe"], "a_file\nb,file\n"),
        (&["-m", "--quoting-style=c"], "\"a_file\", \"b,file\"\n"),
        (&["-m", "--quoting-style=c-maybe"], "a_file, \"b,file\"\n"),
    ];
    for (args, expected) in cases {
        scene.ucmd().args(args).succeeds().stdout_only(expected);
    }
}

#[test]
fn test_ls_align_unquoted() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("elf two");
    at.touch("foobar");
    at.touch("CAPS");
    at.touch("'quoted'");

    // In TTY
    #[cfg(unix)]
    scene
        .ucmd()
        .arg("--color")
        .terminal_simulation(true)
        .succeeds()
        .stdout_only("\"'quoted'\"   CAPS  'elf two'   foobar\r\n");
    //                                  ^      ^          ^
    //                                  space  no-space   space

    // The same should happen with format columns/across
    // and shell quoting style, except for the `\r` at the end.
    for format in &["--format=column", "--format=across"] {
        scene
            .ucmd()
            .arg("--color")
            .arg(format)
            .arg("--quoting-style=shell")
            .succeeds()
            .stdout_only("\"'quoted'\"   CAPS  'elf two'   foobar\n");
        //                                  ^      ^          ^
        //                                  space  no-space   space
    }
}

#[test]
fn test_ls_color_does_not_make_quoted_names_align_as_unquoted() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("dir one");
    at.touch("file one");

    let args = ["-C", "-T0", "-w=80", "--quoting-style=shell-escape-always"];

    let plain = scene
        .ucmd()
        .args(&args)
        .arg("--color=never")
        .succeeds()
        .stdout_move_str();
    let colored = scene
        .ucmd()
        .args(&args)
        .arg("--color=always")
        .succeeds()
        .stdout_move_str();

    let ansi_re = Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").unwrap();
    assert_eq!(ansi_re.replace_all(&colored, ""), plain);

    let long_args = ["-l", "--quoting-style=shell-escape-always"];
    let plain = scene
        .ucmd()
        .args(&long_args)
        .arg("--color=never")
        .succeeds()
        .stdout_move_str();
    let colored = scene
        .ucmd()
        .args(&long_args)
        .arg("--color=always")
        .succeeds()
        .stdout_move_str();

    assert_eq!(ansi_re.replace_all(&colored, ""), plain);
}

#[test]
fn test_ls_align_unquoted_multiline() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("one");
    at.touch("two");
    at.touch("three_long");
    at.touch("four_long");
    at.touch("five");
    at.touch("s ix");
    at.touch("s even");
    at.touch("eight_long_long");
    at.touch("nine");
    at.touch("ten");

    // In TTY
    #[cfg(unix)]
    scene
        .ucmd()
        .arg("--color")
        .terminal_simulation(true)
        .succeeds()
        .stdout_only(concat!(
            " eight_long_long   four_long   one      's ix'   three_long\r\n",
            " five              nine       's even'   ten     two\r\n"
        ));
}

#[test]
fn test_ls_ignore_hide() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("README.md");
    at.touch("CONTRIBUTING.md");
    at.touch("some_other_file");
    at.touch("READMECAREFULLY.md");

    scene
        .ucmd()
        .arg("--hide=*")
        .arg("-1")
        .succeeds()
        .stdout_only("");

    scene
        .ucmd()
        .arg("--ignore=*")
        .arg("-1")
        .succeeds()
        .stdout_only("");

    scene
        .ucmd()
        .arg("--ignore=irrelevant pattern")
        .arg("-1")
        .succeeds()
        .stdout_only("CONTRIBUTING.md\nREADME.md\nREADMECAREFULLY.md\nsome_other_file\n");

    scene
        .ucmd()
        .arg("--ignore=README*.md")
        .arg("-1")
        .succeeds()
        .stdout_only("CONTRIBUTING.md\nsome_other_file\n");

    scene
        .ucmd()
        .arg("--hide=README*.md")
        .arg("-1")
        .succeeds()
        .stdout_only("CONTRIBUTING.md\nsome_other_file\n");

    scene
        .ucmd()
        .arg("--ignore=*.md")
        .arg("-1")
        .succeeds()
        .stdout_only("some_other_file\n");

    scene
        .ucmd()
        .arg("-a")
        .arg("--ignore=*.md")
        .arg("-1")
        .succeeds()
        .stdout_only(".\n..\nsome_other_file\n");

    scene
        .ucmd()
        .arg("-a")
        .arg("--hide=*.md")
        .arg("-1")
        .succeeds()
        .stdout_only(".\n..\nCONTRIBUTING.md\nREADME.md\nREADMECAREFULLY.md\nsome_other_file\n");

    scene
        .ucmd()
        .arg("-A")
        .arg("--ignore=*.md")
        .arg("-1")
        .succeeds()
        .stdout_only("some_other_file\n");

    scene
        .ucmd()
        .arg("-A")
        .arg("--hide=*.md")
        .arg("-1")
        .succeeds()
        .stdout_only("CONTRIBUTING.md\nREADME.md\nREADMECAREFULLY.md\nsome_other_file\n");

    // Stacking multiple patterns
    scene
        .ucmd()
        .arg("--ignore=README*")
        .arg("--ignore=CONTRIBUTING*")
        .arg("-1")
        .succeeds()
        .stdout_only("some_other_file\n");

    scene
        .ucmd()
        .arg("--hide=README*")
        .arg("--ignore=CONTRIBUTING*")
        .arg("-1")
        .succeeds()
        .stdout_only("some_other_file\n");

    scene
        .ucmd()
        .arg("--hide=README*")
        .arg("--hide=CONTRIBUTING*")
        .arg("-1")
        .succeeds()
        .stdout_only("some_other_file\n");

    // Invalid patterns
    scene
        .ucmd()
        .arg("--ignore=READ[ME")
        .arg("-1")
        .succeeds()
        .stderr_contains("Invalid pattern")
        .stdout_is("CONTRIBUTING.md\nREADME.md\nREADMECAREFULLY.md\nsome_other_file\n");

    scene
        .ucmd()
        .arg("--hide=READ[ME")
        .arg("-1")
        .succeeds()
        .stderr_contains("Invalid pattern")
        .stdout_is("CONTRIBUTING.md\nREADME.md\nREADMECAREFULLY.md\nsome_other_file\n");
}

#[test]
#[cfg(unix)]
fn test_ls_ignore_backups() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("somefile");
    at.touch("somebackup~");
    at.touch(".somehiddenfile");
    at.touch(".somehiddenbackup~");

    scene.ucmd().arg("-B").succeeds().stdout_is("somefile\n");
    scene
        .ucmd()
        .arg("--ignore-backups")
        .succeeds()
        .stdout_is("somefile\n");

    scene
        .ucmd()
        .arg("-aB")
        .succeeds()
        .stdout_contains(".somehiddenfile")
        .stdout_contains("somefile")
        .stdout_does_not_contain("somebackup")
        .stdout_does_not_contain(".somehiddenbackup~");

    scene
        .ucmd()
        .arg("-a")
        .arg("--ignore-backups")
        .succeeds()
        .stdout_contains(".somehiddenfile")
        .stdout_contains("somefile")
        .stdout_does_not_contain("somebackup")
        .stdout_does_not_contain(".somehiddenbackup~");
}

// This test fails on windows, see details at #3985
#[cfg(not(windows))]
#[test]
fn test_ls_ignore_explicit_period() {
    // In ls ignore patterns, leading periods must be explicitly specified
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;
    at.touch(".hidden.yml");
    at.touch("regular.yml");

    scene
        .ucmd()
        .arg("-a")
        .arg("--ignore")
        .arg("?hidden.yml")
        .succeeds()
        .stdout_contains(".hidden.yml")
        .stdout_contains("regular.yml");

    scene
        .ucmd()
        .arg("-a")
        .arg("--ignore")
        .arg("*.yml")
        .succeeds()
        .stdout_contains(".hidden.yml")
        .stdout_does_not_contain("regular.yml");

    // Leading period is explicitly specified
    scene
        .ucmd()
        .arg("-a")
        .arg("--ignore")
        .arg(".*.yml")
        .succeeds()
        .stdout_does_not_contain(".hidden.yml")
        .stdout_contains("regular.yml");
}

// This test fails on windows, see details at #3985
#[cfg(not(windows))]
#[test]
fn test_ls_ignore_negation() {
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;
    at.touch("apple");
    at.touch("boy");

    scene
        .ucmd()
        .arg("--ignore")
        .arg("[!a]*")
        .succeeds()
        .stdout_contains("apple")
        .stdout_does_not_contain("boy");

    scene
        .ucmd()
        .arg("--ignore")
        .arg("[^a]*")
        .succeeds()
        .stdout_contains("apple")
        .stdout_does_not_contain("boy");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_directory() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("some_dir");
    at.symlink_dir("some_dir", "sym_dir");

    at.touch(Path::new("some_dir").join("nested_file").to_str().unwrap());

    scene
        .ucmd()
        .arg("some_dir")
        .succeeds()
        .stdout_is("nested_file\n");

    scene
        .ucmd()
        .arg("--directory")
        .arg("some_dir")
        .succeeds()
        .stdout_is("some_dir\n");

    scene
        .ucmd()
        .arg("sym_dir")
        .succeeds()
        .stdout_is("nested_file\n");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_deref_command_line() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("some_file");
    at.symlink_file("some_file", "sym_file");

    scene
        .ucmd()
        .arg("sym_file")
        .succeeds()
        .stdout_is("sym_file\n");

    // -l changes the default to no dereferencing
    scene
        .ucmd()
        .arg("-l")
        .arg("sym_file")
        .succeeds()
        .stdout_contains("sym_file ->");

    scene
        .ucmd()
        .arg("--dereference-command-line-symlink-to-dir")
        .arg("sym_file")
        .succeeds()
        .stdout_is("sym_file\n");

    scene
        .ucmd()
        .arg("-l")
        .arg("--dereference-command-line-symlink-to-dir")
        .arg("sym_file")
        .succeeds()
        .stdout_contains("sym_file ->");

    scene
        .ucmd()
        .arg("--dereference-command-line")
        .arg("sym_file")
        .succeeds()
        .stdout_is("sym_file\n");

    let result = scene
        .ucmd()
        .arg("-l")
        .arg("--dereference-command-line")
        .arg("sym_file")
        .succeeds();

    assert!(!result.stdout_str().contains("->"));

    let result = scene.ucmd().arg("-lH").arg("sym_file").succeeds();

    assert!(!result.stdout_str().contains("sym_file ->"));

    // If the symlink is not a command line argument, it must be shown normally
    scene
        .ucmd()
        .arg("-l")
        .arg("--dereference-command-line")
        .succeeds()
        .stdout_contains("sym_file ->");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_deref_command_line_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("some_dir");
    at.symlink_dir("some_dir", "sym_dir");

    at.touch(Path::new("some_dir").join("nested_file").to_str().unwrap());

    scene
        .ucmd()
        .arg("sym_dir")
        .succeeds()
        .stdout_contains("nested_file");

    scene
        .ucmd()
        .arg("-l")
        .arg("sym_dir")
        .succeeds()
        .stdout_contains("sym_dir ->");

    scene
        .ucmd()
        .arg("--dereference-command-line-symlink-to-dir")
        .arg("sym_dir")
        .succeeds()
        .stdout_contains("nested_file");

    scene
        .ucmd()
        .arg("-l")
        .arg("--dereference-command-line-symlink-to-dir")
        .arg("sym_dir")
        .succeeds()
        .stdout_contains("nested_file");

    scene
        .ucmd()
        .arg("--dereference-command-line")
        .arg("sym_dir")
        .succeeds()
        .stdout_contains("nested_file");

    scene
        .ucmd()
        .arg("-l")
        .arg("--dereference-command-line")
        .arg("sym_dir")
        .succeeds()
        .stdout_contains("nested_file");

    scene
        .ucmd()
        .arg("-lH")
        .arg("sym_dir")
        .succeeds()
        .stdout_contains("nested_file");

    // If the symlink is not a command line argument, it must be shown normally
    scene
        .ucmd()
        .arg("-l")
        .arg("--dereference-command-line")
        .succeeds()
        .stdout_contains("sym_dir ->");

    scene
        .ucmd()
        .arg("-lH")
        .succeeds()
        .stdout_contains("sym_dir ->");

    scene
        .ucmd()
        .arg("-l")
        .arg("--dereference-command-line-symlink-to-dir")
        .succeeds()
        .stdout_contains("sym_dir ->");

    // --directory does not dereference anything by default
    scene
        .ucmd()
        .arg("-l")
        .arg("--directory")
        .arg("sym_dir")
        .succeeds()
        .stdout_contains("sym_dir ->");

    let result = scene
        .ucmd()
        .arg("-l")
        .arg("--directory")
        .arg("--dereference-command-line-symlink-to-dir")
        .arg("sym_dir")
        .succeeds();

    assert!(!result.stdout_str().ends_with("sym_dir"));

    // --classify does not dereference anything by default
    scene
        .ucmd()
        .arg("-l")
        .arg("--directory")
        .arg("sym_dir")
        .succeeds()
        .stdout_contains("sym_dir ->");

    let result = scene
        .ucmd()
        .arg("-l")
        .arg("--directory")
        .arg("--dereference-command-line-symlink-to-dir")
        .arg("sym_dir")
        .succeeds();

    assert!(!result.stdout_str().ends_with("sym_dir"));
}

#[test]
fn test_ls_sort_extension() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    for filename in [
        "file1",
        "file2",
        "anotherFile",
        ".hidden",
        ".file.1",
        ".file.2",
        "file.1",
        "file.2",
        "anotherFile.1",
        "anotherFile.2",
        "file.ext",
        "file.debug",
        "anotherFile.ext",
        "anotherFile.debug",
        "file-1.ext",
    ] {
        at.touch(filename);
    }

    let expected = vec![
        "anotherFile",
        "file1",
        "file2",
        ".",
        "..",
        ".file.1",
        "anotherFile.1",
        "file.1",
        ".file.2",
        "anotherFile.2",
        "file.2",
        "anotherFile.debug",
        "file.debug",
        "anotherFile.ext",
        "file-1.ext",
        "file.ext",
        ".hidden",
    ];

    let result = scene.ucmd().arg("-1aX").succeeds();
    assert_eq!(result.stdout_str().lines().collect::<Vec<_>>(), expected);

    let result = scene.ucmd().arg("-1a").arg("--sort=extension").succeeds();
    assert_eq!(result.stdout_str().lines().collect::<Vec<_>>(), expected);
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_ls_path() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file1 = "file1";
    let file2 = "file2";
    let dir = "dir";
    let path = &format!("{dir}/{file2}");

    at.mkdir(dir);
    at.touch(file1);
    at.touch(path);

    let expected_stdout = &format!("{path}\n");
    scene.ucmd().arg(path).succeeds().stdout_is(expected_stdout);

    let expected_stdout = &format!("./{path}\n");
    scene
        .ucmd()
        .arg(format!("./{path}"))
        .succeeds()
        .stdout_is(expected_stdout);

    let abs_path = format!("{}/{path}", at.as_string());
    let expected_stdout = format!("{abs_path}\n");

    scene
        .ucmd()
        .arg(&abs_path)
        .succeeds()
        .stdout_is(expected_stdout);

    let expected_stdout = format!("{path}\n{file1}\n");
    scene
        .ucmd()
        .arg(file1)
        .arg(path)
        .succeeds()
        .stdout_is(expected_stdout);
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_dangling_symlinks() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("temp_dir");
    at.symlink_file("does_not_exist", "temp_dir/dangle");

    scene
        .ucmd()
        .arg("-L")
        .arg("temp_dir/dangle")
        .fails_with_code(2);
    scene
        .ucmd()
        .arg("-H")
        .arg("temp_dir/dangle")
        .fails_with_code(2);

    scene
        .ucmd()
        .arg("temp_dir/dangle")
        .succeeds()
        .stdout_contains("dangle");

    // Non-unix targets look up every entry, so the dangling link is reported there.
    #[cfg(unix)]
    scene
        .ucmd()
        .arg("-L")
        .arg("temp_dir")
        .succeeds()
        .stdout_only("dangle\n");

    scene
        .ucmd()
        .arg("-Li")
        .arg("temp_dir")
        .fails_with_code(1)
        .stderr_contains("cannot access")
        .stderr_contains("No such file or directory")
        .stdout_contains(if cfg!(windows) { "dangle" } else { "? dangle" });

    scene
        .ucmd()
        .arg("-LZ")
        .arg("temp_dir")
        .fails_with_code(1)
        .stderr_contains("cannot access")
        .stderr_contains("No such file or directory")
        .stdout_contains(if cfg!(windows) { "dangle" } else { "? dangle" });

    scene
        .ucmd()
        .arg("-Ll")
        .arg("temp_dir")
        .fails_with_code(1)
        .stdout_contains("l?????????");

    #[cfg(unix)]
    {
        // Check padding is the same for real files and dangling links, in non-long formats
        at.touch("temp_dir/real_file");

        let real_file_res = scene.ucmd().arg("-Li1").arg("temp_dir").fails_with_code(1);
        let real_file_stdout_len = String::from_utf8(real_file_res.stdout().to_owned())
            .ok()
            .unwrap()
            .lines()
            .nth(1)
            .unwrap()
            .strip_suffix("real_file")
            .unwrap()
            .len();

        let dangle_file_res = scene.ucmd().arg("-Li1").arg("temp_dir").fails_with_code(1);
        let dangle_stdout_len = String::from_utf8(dangle_file_res.stdout().to_owned())
            .ok()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .strip_suffix("dangle")
            .unwrap()
            .len();

        assert_eq!(real_file_stdout_len, dangle_stdout_len);
    }
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[rstest::rstest]
#[case::recursive(&["-LR"], "temp_dir:\ndangle\nfile\n")]
#[case::group_directories_first(&["-L", "--group-directories-first"], "dangle\nfile\n")]
#[case::classify(&["-LF"], "dangle@\nfile\n")]
#[case::file_type(&["-L", "--file-type"], "dangle@\nfile\n")]
#[case::slash(&["-Lp"], "dangle\nfile\n")]
fn test_ls_dereference_dangling_entry_type(#[case] args: &[&str], #[case] stdout: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("temp_dir");
    at.symlink_file("does_not_exist", "temp_dir/dangle");
    at.touch("temp_dir/file");

    ucmd.args(args)
        .arg("temp_dir")
        .fails_with_code(1)
        .stdout_is(stdout)
        .stderr_is(format!(
            "ls: cannot access 'temp_dir{}dangle': No such file or directory\n",
            std::path::MAIN_SEPARATOR
        ));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[rstest::rstest]
#[case::no_operand(&[], "dangle")]
#[case::dot(&["."], "dangle")]
#[case::dot_slash(&["./"], "./dangle")]
fn test_ls_dereference_dangling_in_dot(#[case] operands: &[&str], #[case] name: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("does_not_exist", "dangle");

    ucmd.arg("-LF")
        .args(operands)
        .fails_with_code(1)
        .stdout_is("dangle@\n")
        .stderr_is(format!(
            "ls: cannot access '{name}': No such file or directory\n"
        ));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_long_self_referential_dir_lists_contents() {
    // `ls -l` for a directory referenced via `.` (e.g. run from inside a symlinked
    // directory) must list its contents, not show a `. -> target` link entry. On
    // Windows/Redox a `.` in a symlinked dir was reported as the symlink itself
    // (issues #6467, #7873). A named symlink-to-dir argument must still be a link.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("real");
    at.touch("real/inside");
    at.symlink_dir("real", "link");

    // Run from inside the symlinked directory: the implicit `.` is the directory
    // itself, so its contents must be listed, never shown as a `-> target` link.
    scene
        .ucmd()
        .arg("-l")
        .current_dir(at.plus("link"))
        .succeeds()
        .stdout_contains("inside")
        .stdout_does_not_contain("-> ");

    // A named symlink-to-dir argument is still shown as a link, not dereferenced.
    scene
        .ucmd()
        .arg("-l")
        .arg("link")
        .succeeds()
        .stdout_contains("link ->");
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_ls_context1() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("test skipped: Kernel has no support for SElinux context");
        return;
    }

    let file = "test_ls_context_file";
    let expected = format!("unconfined_u:object_r:user_tmp_t:s0 {file}\n");
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch(file);
    ucmd.args(&["-Z", file]).succeeds().stdout_is(expected);
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_ls_context2() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("test skipped: Kernel has no support for SElinux context");
        return;
    }
    let ts = TestScenario::new(util_name!());
    for c_flag in ["-Z", "--context"] {
        ts.ucmd()
            .args(&[c_flag, "/"])
            .succeeds()
            .stdout_only(unwrap_or_return!(expected_result(&ts, &[c_flag, "/"])).stdout_str());
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_ls_context_long() {
    if !uucore::selinux::is_selinux_enabled() {
        return;
    }
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("foo");
    for c_flag in ["-Zl", "-Zal"] {
        let result = scene.ucmd().args(&[c_flag, "foo"]).succeeds();

        let line: Vec<_> = result.stdout_str().split(' ').collect();
        assert!(line[0].ends_with('.'));
        assert!(line[4].starts_with("unconfined_u"));
        validate_selinux_context(line[4]);
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_ls_context_format() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("test skipped: Kernel has no support for SElinux context");
        return;
    }
    let ts = TestScenario::new(util_name!());
    // NOTE:
    // --format=long/verbose matches the output of GNU's ls for --context
    // except for the size count which may differ to the size count reported by GNU's ls.
    for word in [
        "across",
        "commas",
        "horizontal",
        // "long",
        "single-column",
        // "verbose",
        "vertical",
    ] {
        let format = format!("--format={word}");
        ts.ucmd()
            .args(&["-Z", format.as_str(), "/"])
            .succeeds()
            .stdout_only(
                unwrap_or_return!(expected_result(&ts, &["-Z", format.as_str(), "/"])).stdout_str(),
            );
    }
}

/// Helper function to validate `SELinux` context format
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn validate_selinux_context(context: &str) {
    assert!(
        context.contains(':'),
        "Expected SELinux context format (user:role:type:level), got: {context}"
    );

    assert_eq!(
        context.split(':').count(),
        4,
        "SELinux context should have 4 components separated by colons, got: {context}"
    );
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_ls_selinux_context_format() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("test skipped: Kernel has no support for SElinux context");
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("file");
    at.symlink_file("file", "link");

    // Test that ls -lnZ properly shows the context
    for file in ["file", "link"] {
        let result = scene.ucmd().args(&["-lnZ", file]).succeeds();
        let output = result.stdout_str();

        let lines: Vec<&str> = output.lines().collect();
        assert!(!lines.is_empty(), "Output should contain at least one line");

        let first_line = lines[0];
        let parts: Vec<&str> = first_line.split_whitespace().collect();
        assert!(parts.len() >= 6, "Line should have at least 6 fields");

        // The 5th field (0-indexed position 4) should contain the SELinux context
        // Format: permissions links owner group context size date time name
        let context = parts[4];
        validate_selinux_context(context);
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_ls_selinux_context_indicator() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("test skipped: Kernel has no support for SElinux context");
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("file");
    at.symlink_file("file", "link");

    // Test that ls -l shows "." indicator for files with SELinux contexts
    for file in ["file", "link"] {
        let result = scene.ucmd().args(&["-l", file]).succeeds();
        let output = result.stdout_str();

        // The 11th character should be "." indicating SELinux context
        // -rw-rw-r--. (permissions + context indicator)
        let lines: Vec<&str> = output.lines().collect();
        assert!(!lines.is_empty(), "Output should contain at least one line");

        let first_line = lines[0];
        let chars: Vec<char> = first_line.chars().collect();
        assert!(
            chars.len() >= 11,
            "Line should be at least 11 characters long"
        );

        // The 11th character (0-indexed position 10) should be "." for SELinux context
        assert_eq!(
            chars[10], '.',
            "Expected '.' indicator for SELinux context in position 11, got '{}' in line: {first_line}",
            chars[10],
        );
    }

    // Test that ls -lnZ properly shows the context
    for file in ["file", "link"] {
        let result = scene.ucmd().args(&["-lnZ", file]).succeeds();
        let output = result.stdout_str();

        let lines: Vec<&str> = output.lines().collect();
        assert!(!lines.is_empty(), "Output should contain at least one line");

        let first_line = lines[0];
        let parts: Vec<&str> = first_line.split_whitespace().collect();
        assert!(parts.len() >= 6, "Line should have at least 6 fields");

        // The 5th field (0-indexed position 4) should contain the SELinux context
        // Format: permissions links owner group context size date time name
        validate_selinux_context(parts[4]);
    }
}

#[test]
#[allow(non_snake_case)]
fn test_ls_a_A() {
    let scene = TestScenario::new(util_name!());

    scene
        .ucmd()
        .arg("-A")
        .arg("-a")
        .succeeds()
        .stdout_contains(".")
        .stdout_contains("..");

    scene
        .ucmd()
        .arg("-a")
        .arg("-A")
        .succeeds()
        .stdout_does_not_contain(".")
        .stdout_does_not_contain("..");
}

#[test]
#[allow(non_snake_case)]
fn test_ls_multiple_a_A() {
    let scene = TestScenario::new(util_name!());

    scene
        .ucmd()
        .arg("-a")
        .arg("-a")
        .succeeds()
        .stdout_contains(".")
        .stdout_contains("..");

    scene
        .ucmd()
        .arg("-A")
        .arg("-A")
        .succeeds()
        .stdout_does_not_contain(".")
        .stdout_does_not_contain("..");
}

#[test]
#[cfg(feature = "ln")]
fn test_ls_quoting() {
    let scene = TestScenario::new(util_name!());

    scene
        .ccmd("ln")
        .arg("-s")
        .arg("'need quoting'")
        .arg("symlink")
        .succeeds();
    scene
        .ucmd()
        .arg("-l")
        .arg("--quoting-style=shell-escape")
        .arg("symlink")
        .succeeds()
        .stdout_contains("\'need quoting\'");
}

#[test]
#[cfg(feature = "ln")]
fn test_ls_quoting_color() {
    let scene = TestScenario::new(util_name!());

    scene
        .ccmd("ln")
        .arg("-s")
        .arg("'need quoting'")
        .arg("symlink")
        .succeeds();
    scene
        .ucmd()
        .arg("-l")
        .arg("--quoting-style=shell-escape")
        .arg("--color=auto")
        .arg("symlink")
        .succeeds()
        .stdout_contains("\'need quoting\'");
}

#[test]
fn test_ls_dereference_looped_symlinks_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("loop");
    at.relative_symlink_dir(path!("..", "loop"), path!("loop", "sub"));

    ucmd.args(&["-RL", "loop"])
        .fails_with_code(2)
        .stderr_contains("not listing already-listed directory");
}

#[test]
fn test_dereference_dangling_color() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.relative_symlink_file("wat", "nonexistent");
    let out_exp = ucmd.args(&["--color"]).succeeds().stdout_move_str();

    let (at, mut ucmd) = at_and_ucmd!();
    at.relative_symlink_file("wat", "nonexistent");
    ucmd.args(&["-L", "--color"])
        .fails_with_code(1)
        .stderr_contains("No such file or directory")
        .stdout_is(out_exp);
}

#[test]
fn test_dereference_symlink_dir_color() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir1_link = &path!("dir1", "link");
    let parent_dir2 = path!("..", "dir2");

    at.mkdir("dir1");
    at.mkdir(dir1_link);
    let out_exp = ucmd.args(&["--color", "dir1"]).succeeds().stdout_move_str();

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir1");
    at.mkdir("dir2");
    at.relative_symlink_dir(parent_dir2, dir1_link);
    ucmd.args(&["-L", "--color", "dir1"])
        .succeeds()
        .stdout_is(out_exp);
}

#[test]
fn test_dereference_symlink_file_color() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir1_link = &path!("dir1", "link");

    at.mkdir("dir1");
    at.touch(dir1_link);
    let out_exp = ucmd.args(&["--color", "dir1"]).succeeds().stdout_move_str();

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir1");
    at.touch("file");
    at.relative_symlink_file(path!("..", "file"), dir1_link);
    ucmd.args(&["-L", "--color", "dir1"])
        .succeeds()
        .stdout_is(out_exp);
}

/// Symlink chain target should be colored by final target type, not as symlink (#8934).
#[test]
fn test_symlink_chain_target_color() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    at.relative_symlink_file("file", "link1");
    at.relative_symlink_file("link1", "link2");
    let out = ucmd
        .args(&["-l", "--color=always", "link2"])
        .succeeds()
        .stdout_move_str();
    let target = out.split("->").nth(1).unwrap();
    assert!(!target.contains("36m")); // 36m = cyan (symlink color)
}

/// Symlink target should be colored by extension (e.g., .tar.gz shows as archive color).
#[test]
fn test_symlink_target_extension_color() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("archive.tar.gz");
    at.relative_symlink_file("archive.tar.gz", "link");
    let out = ucmd
        .env("LS_COLORS", "*.tar.gz=31:or=33")
        .args(&["-l", "--color=always", "link"])
        .succeeds()
        .stdout_move_str();
    let target = out.split("->").nth(1).unwrap();
    assert!(target.contains("31m")); // 31 = red (our configured archive color)
}

#[test]
fn test_layout_numbers_use_the_same_radix_for_width_and_tab_size() {
    let scene = TestScenario::new(util_name!());
    for name in ["a", "b", "c", "d"] {
        scene.fixtures.touch(name);
    }
    for eight in ["8", "010", "0x8", "0X8", " +0x8", "+010", "0b1000"] {
        scene
            .ucmd()
            .args(&["-C", "-w", eight, "-T0"])
            .succeeds()
            .stdout_only("a  c\nb  d\n");
    }
    for option in ["--width", "--tabsize"] {
        for invalid in ["08", "0x", "0x+8", "++1", "8 ", "999999999999x"] {
            scene
                .ucmd()
                .args(&[option, invalid])
                .fails_with_code(2)
                .no_stdout()
                .stderr_contains(invalid);
        }
    }
    scene.fixtures.touch("aaaaaaaa");
    for eight in ["8", "010", "0x8", "+010", " 8"] {
        scene
            .ucmd()
            .args(&["-C", "-w18", "-T", eight])
            .succeeds()
            .stdout_only("a\t  b  d\naaaaaaaa  c\n");
    }
}

#[test]
fn test_layout_environment_only_applies_to_width_dependent_formats() {
    let scene = TestScenario::new(util_name!());
    for name in ["a", "b", "c", "d"] {
        scene.fixtures.touch(name);
    }
    scene
        .ucmd()
        .env("COLUMNS", "0x8")
        .env("TABSIZE", "08")
        .arg("-C")
        .succeeds()
        .stdout_is("a  c\nb  d\n")
        .stderr_is("ls: ignoring invalid tab size in environment variable TABSIZE: '08'\n");
    for args in [&["-1"][..], &["-l"], &["-C", "-w8", "-T4"]] {
        scene
            .ucmd()
            .env("COLUMNS", "bad")
            .env("TABSIZE", "bad")
            .args(args)
            .succeeds()
            .no_stderr();
    }
}

#[test]
fn test_tabsize_option() {
    let scene = TestScenario::new(util_name!());

    for valid in ["3", "0", "0xff"] {
        scene.ucmd().args(&["-T", valid]).succeeds();
    }
    scene.ucmd().args(&["--tabsize", "0"]).succeeds();
    for invalid in ["-3", "a", "3.14"] {
        scene
            .ucmd()
            .arg(format!("--tabsize={invalid}"))
            .fails()
            .stderr_is(format!("ls: invalid tab size: '{invalid}'\n"));
    }
    scene.ucmd().arg("-T").fails();
}

#[cfg(all(unix, not(target_vendor = "apple")))]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_grid_preserves_native_names_and_literal_replacement_characters() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    let scene = TestScenario::new(util_name!());
    for name in [b"a\xff".as_slice(), b"bx", b"c\xef\xbf\xbd", b"dx"] {
        scene.fixtures.touch(OsStr::from_bytes(name));
    }
    for (direction, tabs, expected) in [
        ("-C", "-T0", b"a\xff  c\xef\xbf\xbd\nbx  dx\n".as_slice()),
        ("-x", "-T0", b"a\xff  bx\nc\xef\xbf\xbd  dx\n"),
        ("-C", "-T4", b"a\xff\tc\xef\xbf\xbd\nbx\tdx\n"),
        ("-x", "-T4", b"a\xff\tbx\nc\xef\xbf\xbd\tdx\n"),
    ] {
        scene
            .ucmd()
            .env("LC_ALL", "C.UTF-8")
            .args(&[direction, "-N", "-w6", tabs])
            .succeeds()
            .stdout_only_bytes(expected);
    }
    // An invalid byte must not force a new row at the C locale width limit.
    for locale in ["C", "POSIX"] {
        scene
            .ucmd()
            .env("LC_ALL", locale)
            .args(&["-CN", "-w5", "-T0"])
            .arg(OsStr::from_bytes(b"a\xff"))
            .arg("bx")
            .succeeds()
            .stdout_only_bytes(b"a\xff  bx\n");
    }
}

#[test]
fn test_tabsize_formatting() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("aaaaaaaa");
    at.touch("bbbb");
    at.touch("cccc");
    at.touch("dddddddd");

    scene
        .ucmd()
        .args(&["-x", "-w18", "-T4"])
        .succeeds()
        .stdout_is("aaaaaaaa  bbbb\ncccc\t  dddddddd\n");

    scene
        .ucmd()
        .args(&["-C", "-w18", "-T4"])
        .succeeds()
        .stdout_is("aaaaaaaa  cccc\nbbbb\t  dddddddd\n");

    scene
        .ucmd()
        .args(&["-x", "-w18", "-T2"])
        .succeeds()
        .stdout_is("aaaaaaaa\tbbbb\ncccc\t\t\tdddddddd\n");

    scene
        .ucmd()
        .args(&["-C", "-w18", "-T2"])
        .succeeds()
        .stdout_is("aaaaaaaa\tcccc\nbbbb\t\t\tdddddddd\n");

    scene
        .ucmd()
        .args(&["-x", "-w18", "-T0"])
        .succeeds()
        .stdout_is("aaaaaaaa  bbbb\ncccc      dddddddd\n");

    // use spaces
    scene
        .ucmd()
        .args(&["-C", "-w18", "-T0"])
        .succeeds()
        .stdout_is("aaaaaaaa  cccc\nbbbb      dddddddd\n");
}

#[cfg(all(unix, not(target_os = "android")))]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_device_number() {
    use std::fs::{metadata, read_dir};
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use uucore::libc::{dev_t, major, minor};

    let dev_dir = read_dir("/dev").unwrap();
    // let's use the first device for test
    let blk_dev = dev_dir
        .map(|res_entry| res_entry.unwrap())
        .find(|entry| {
            entry.file_type().unwrap().is_block_device()
                || entry.file_type().unwrap().is_char_device()
        })
        .expect("Expect a block/char device");
    let blk_dev_path = blk_dev.path();
    let blk_dev_meta = metadata(blk_dev_path.as_path()).unwrap();
    let blk_dev_number = blk_dev_meta.rdev() as dev_t;
    let (major, minor) = (major(blk_dev_number), minor(blk_dev_number));
    let major_minor_str = format!("{major}, {minor}");

    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("-l")
        .arg(blk_dev_path.to_str().expect("should be UTF-8 encoded"))
        .succeeds()
        .stdout_contains(major_minor_str);
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_invalid_utf8() {
    let (at, mut ucmd) = at_and_ucmd!();

    let filename = OsStr::from_bytes(b"-\xE0-foo");
    at.touch(filename);
    ucmd.succeeds();
}

#[cfg(all(unix, feature = "chmod"))]
#[test]
fn test_ls_perm_io_errors() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("d");
    at.symlink_file("/", "d/s");
    at.touch("d/f");

    scene.ccmd("chmod").arg("600").arg("d").succeeds();

    scene
        .ucmd()
        .arg("-l")
        .arg("d")
        .fails_with_code(1)
        .stderr_contains("Permission denied")
        .stdout_contains("total 0")
        .stdout_contains("l????????? ? ? ? ?            ? s")
        .stdout_contains("-????????? ? ? ? ?            ? f");
}

#[test]
fn test_ls_dired_implies_long() {
    let scene = TestScenario::new(util_name!());

    scene
        .ucmd()
        .arg("--dired")
        .succeeds()
        .stdout_does_not_contain("//DIRED//")
        .stdout_contains("  total 0")
        .stdout_contains("//DIRED-OPTIONS// --quoting-style");
}

// Regression test for issue #14775.
#[test]
fn test_ls_dired_quoting_style_name() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");

    for style in [
        "literal",
        "shell",
        "shell-always",
        "shell-escape",
        "shell-escape-always",
        "c",
        "escape",
        "locale",
        "clocale",
    ] {
        scene
            .ucmd()
            .env("LC_ALL", "C")
            .args(&["-l", "--dired", &format!("--quoting-style={style}"), "dir"])
            .succeeds()
            .stdout_contains(format!("//DIRED-OPTIONS// --quoting-style={style}"));
    }

    for (opt, style) in [("-N", "literal"), ("-Q", "c"), ("-b", "escape")] {
        scene
            .ucmd()
            .env("LC_ALL", "C")
            .args(&["-l", "--dired", opt, "dir"])
            .succeeds()
            .stdout_contains(format!("//DIRED-OPTIONS// --quoting-style={style}"));
    }
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_ls_dired_hyperlink() {
    // we will have link but not the DIRED output
    // note that the order matters
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.touch("dir/a");
    scene
        .ucmd()
        .arg("--dired")
        .arg("--hyperlink")
        .arg("-R")
        .succeeds()
        .stdout_contains("file://")
        .stdout_contains("-rw") // we should have the long output
        // even if dired isn't actually run
        .stdout_does_not_contain("//DIRED//");
    // dired is passed after hyperlink
    // so we will have DIRED output
    scene
        .ucmd()
        .arg("--hyperlink")
        .arg("--dired")
        .arg("-R")
        .succeeds()
        .stdout_does_not_contain("file://")
        .stdout_contains("//DIRED//");
}

#[test]
fn test_ls_dired_order_format() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.touch("dir/a");
    scene
        .ucmd()
        .arg("--dired")
        .arg("--format=vertical")
        .arg("-R")
        .succeeds()
        .stdout_does_not_contain("//DIRED//");
    scene
        .ucmd()
        .arg("--format=vertical")
        .arg("--dired")
        .arg("-R")
        .succeeds()
        .stdout_contains("//DIRED//");
}

#[test]
fn test_ls_dired_format_precedence_is_positional() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("a");

    // A later format option wins over --dired ...
    for format in ["-C", "--format=single-column"] {
        scene
            .ucmd()
            .args(&["--dired", format, "a"])
            .succeeds()
            .stdout_only("a\n");
    }
    // ... and a later --dired wins over the format option.
    let result = scene.ucmd().args(&["-C", "--dired", "a"]).succeeds();
    assert_eq!(dired_names(result.stdout_str()), ["a"]);

    // -1 after --dired has no effect, exactly as after -l.
    let result = scene.ucmd().args(&["--dired", "-1", "a"]).succeeds();
    assert_eq!(dired_names(result.stdout_str()), ["a"]);

    // A later long-format option restores both the long listing and dired.
    let result = scene.ucmd().args(&["--dired", "-C", "-g", "a"]).succeeds();
    assert_eq!(dired_names(result.stdout_str()), ["a"]);
}

#[test]
fn test_ls_dired_position_vs_hyperlink() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("a");

    // A --hyperlink option after --dired does not move --dired: with
    // hyperlinks left disabled, both the long format and the dired output
    // survive an earlier -C ...
    let result = scene
        .ucmd()
        .args(&["-C", "--dired", "--hyperlink=never", "a"])
        .succeeds();
    assert_eq!(dired_names(result.stdout_str()), ["a"]);
    // ... and with hyperlinks enabled, only the dired output is cancelled.
    scene
        .ucmd()
        .args(&["-C", "--dired", "--hyperlink", "a"])
        .succeeds()
        .stdout_matches(&Regex::new(r"^-([r-][w-][xt-]){3}").unwrap())
        .stdout_contains("file://")
        .stdout_does_not_contain("//DIRED//");
}

#[test]
fn test_ls_dired_lookalike_operand() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("-D");

    // An operand that merely looks like the option is not the option.
    scene
        .ucmd()
        .args(&["--zero", "--", "-D"])
        .succeeds()
        .stdout_only("-D\0");
}

#[cfg(unix)]
#[test]
fn test_ls_dired_terminal_keeps_default_quoting() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("a b");
    at.touch("a b/x");

    // On a terminal the default quoting style is shell-escape, with or without
    // --dired, and the offsets cover the quoted names, directory headers
    // included.
    let result = scene
        .ucmd()
        .args(&["--dired", "-R", "a b"])
        .terminal_simulation(true)
        .succeeds();
    // The pty turns every \n into \r\n, which the offsets do not account for.
    let stdout = result.stdout_str().replace("\r\n", "\n");
    assert_eq!(dired_names(&stdout), ["x"]);
    assert_eq!(subdired_names(&stdout), ["'a b'"]);
    assert!(stdout.contains("//DIRED-OPTIONS// --quoting-style=shell-escape"));
}

#[test]
fn test_ls_dired_offsets_follow_quoted_dir_headers() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("a b");
    at.touch("a b/x");
    at.mkdir("it's");
    at.touch("it's/y");

    // Quoting lengthens the directory headers; both offset lists must follow
    // the rendered header rather than the raw path.
    let result = scene
        .ucmd()
        .args(&[
            "--dired",
            "-R",
            "--quoting-style=shell-escape",
            "a b",
            "it's",
        ])
        .succeeds();
    assert_eq!(dired_names(result.stdout_str()), ["x", "y"]);
    assert_eq!(subdired_names(result.stdout_str()), ["'a b'", "\"it's\""]);
}

#[test]
fn test_ls_dired_and_zero_are_incompatible() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("a");

    scene
        .ucmd()
        .args(&["--dired", "-l", "--zero"])
        .fails_with_code(2)
        .stderr_contains("--dired and --zero are incompatible");

    // A later non-long format cancels dired, so --zero is allowed.
    scene
        .ucmd()
        .args(&["--dired", "-C", "--zero", "a"])
        .succeeds()
        .stdout_only("a\0");
}

#[test]
fn test_ls_dired_recursive() {
    let scene = TestScenario::new(util_name!());

    scene
        .ucmd()
        .arg("--dired")
        .arg("-l")
        .arg("-R")
        .succeeds()
        .stdout_does_not_contain("//DIRED//")
        .stdout_contains("  total 0")
        .stdout_contains("//SUBDIRED// 2 3")
        .stdout_contains("//DIRED-OPTIONS// --quoting-style");
}

#[test]
fn test_ls_dired_subdired_multiple_dirs_non_recursive() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("dir1");
    at.mkdir("dir2");
    at.touch("dir1/a");
    at.touch("dir2/b");

    let result = scene
        .ucmd()
        .arg("--dired")
        .arg("dir1")
        .arg("dir2")
        .succeeds();

    let output = result.stdout_str().to_string();
    let subdired_line = output
        .lines()
        .find(|&line| line.starts_with("//SUBDIRED//"))
        .unwrap();
    let positions: Vec<usize> = subdired_line
        .split_whitespace()
        .skip(1)
        .map(|s| s.parse().unwrap())
        .collect();

    assert_eq!(positions.len() % 2, 0); // Ensure there's an even number of positions

    let dirnames: Vec<String> = positions
        .chunks(2)
        .map(|chunk| {
            let start_pos = chunk[0];
            let end_pos = chunk[1];
            String::from_utf8(output.as_bytes()[start_pos..end_pos].to_vec())
                .unwrap()
                .trim()
                .to_string()
        })
        .collect();

    assert_eq!(dirnames, vec!["dir1", "dir2"]);
}

#[test]
fn test_ls_dired_outputs_parent_offset() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.mkdir("dir/a");
    scene
        .ucmd()
        .arg("--dired")
        .arg("dir")
        .arg("-R")
        .succeeds()
        .stdout_contains("//DIRED//");
}

#[test]
fn test_ls_dired_outputs_same_date_time_format() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.mkdir("dir/a");
    let binding = scene.ucmd().arg("-l").arg("dir").succeeds();
    let long_output_str = binding.stdout_str();
    let split_lines: Vec<&str> = long_output_str.split('\n').collect();
    // the second line should contain the long output which includes date
    let list_line = split_lines.get(1).unwrap();
    // should be same as the dired output
    scene
        .ucmd()
        .arg("--dired")
        .arg("dir")
        .arg("-R")
        .succeeds()
        .stdout_contains(list_line);
}

#[test]
fn test_ls_dired_recursive_multiple() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("d");
    at.mkdir("d/d1");
    at.mkdir("d/d2");
    at.touch("d/d2/a");
    at.touch("d/d2/c2");
    at.touch("d/d1/f1");
    at.touch("d/d1/file-long");

    let mut cmd = scene.ucmd();
    cmd.arg("--dired").arg("-l").arg("-R").arg("d");

    let result = cmd.succeeds();

    let output = result.stdout_str().to_string();
    println!("Output:\n{output}");

    let dired_line = output
        .lines()
        .find(|&line| line.starts_with("//DIRED//"))
        .unwrap();
    let positions: Vec<usize> = dired_line
        .split_whitespace()
        .skip(1)
        .map(|s| s.parse().unwrap())
        .collect();
    println!("Parsed byte positions: {positions:?}");
    assert_eq!(positions.len() % 2, 0); // Ensure there's an even number of positions

    let filenames: Vec<String> = positions
        .chunks(2)
        .map(|chunk| {
            let start_pos = chunk[0];
            let end_pos = chunk[1];
            let filename = String::from_utf8(output.as_bytes()[start_pos..end_pos].to_vec())
                .unwrap()
                .trim()
                .to_string();
            println!("Extracted filename: {filename}");
            filename
        })
        .collect();

    println!("Extracted filenames: {filenames:?}");
    assert_eq!(filenames, vec!["d1", "d2", "f1", "file-long", "a", "c2"]);
}

#[test]
fn test_ls_dired_simple() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    scene
        .ucmd()
        .arg("--dired")
        .arg("-l")
        .succeeds()
        .stdout_contains("  total 0");

    at.mkdir("d");
    at.touch("d/a1");
    let mut cmd = scene.ucmd();
    cmd.arg("--dired").arg("-l").arg("d");
    let result = cmd.succeeds();
    result.stdout_contains("  total 0");
    println!("    result.stdout = {:#?}", result.stdout_str());

    let dired_line = result
        .stdout_str()
        .lines()
        .find(|&line| line.starts_with("//DIRED//"))
        .unwrap();
    let positions: Vec<usize> = dired_line
        .split_whitespace()
        .skip(1)
        .map(|s| s.parse().unwrap())
        .collect();

    assert_eq!(positions.len(), 2);

    let start_pos = positions[0];
    let end_pos = positions[1];

    // Extract the filename using the positions
    let filename =
        String::from_utf8(result.stdout_str().as_bytes()[start_pos..end_pos].to_vec()).unwrap();

    assert_eq!(filename, "a1");
}

#[test]
fn test_ls_dired_symlink_name_only() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("d");
    at.touch("d/target");
    at.relative_symlink_file("target", "d/link");

    let result = scene
        .ucmd()
        .arg("--dired")
        .arg("-l")
        .arg("--color=never")
        .arg("d")
        .succeeds();

    let output = result.stdout_str().to_string();
    assert!(output.contains("link -> target"));

    let dired_line = output
        .lines()
        .find(|&line| line.starts_with("//DIRED//"))
        .unwrap();
    let positions: Vec<usize> = dired_line
        .split_whitespace()
        .skip(1)
        .map(|s| s.parse().unwrap())
        .collect();

    assert_eq!(positions.len() % 2, 0);

    let filenames: Vec<String> = positions
        .chunks(2)
        .map(|chunk| {
            let start_pos = chunk[0];
            let end_pos = chunk[1];
            String::from_utf8(output.as_bytes()[start_pos..end_pos].to_vec())
                .unwrap()
                .trim()
                .to_string()
        })
        .collect();

    assert_eq!(filenames, vec!["link", "target"]);
}

/// Extracts the file names delimited by the //DIRED// byte offsets.
fn dired_names(output: &str) -> Vec<String> {
    names_at_offsets(output, "//DIRED//")
}

/// Extracts the directory headers delimited by the //SUBDIRED// byte offsets.
fn subdired_names(output: &str) -> Vec<String> {
    names_at_offsets(output, "//SUBDIRED//")
}

fn names_at_offsets(output: &str, tag: &str) -> Vec<String> {
    let dired_line = output
        .lines()
        .find(|&line| line.starts_with(tag))
        .unwrap_or_else(|| panic!("no {tag} line in the output"));
    let positions: Vec<usize> = dired_line
        .split_whitespace()
        .skip(1)
        .map(|s| s.parse().unwrap())
        .collect();
    assert_eq!(positions.len() % 2, 0);
    positions
        .chunks(2)
        .map(|chunk| String::from_utf8(output.as_bytes()[chunk[0]..chunk[1]].to_vec()).unwrap())
        .collect()
}

#[test]
fn test_ls_dired_name_boundaries() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("d");
    at.touch("d/target");
    at.relative_symlink_file("target", "d/link");
    at.mkdir("d/sub");
    at.touch("d/with space");

    let quoted = ["link", "sub", "target", "'with space'"];
    let literal = ["link", "sub", "target", "with space"];
    // The quoting style is spelled out in every case: it decides both how the
    // names are rendered and whether they get padded, so leaving it to the
    // default would make the expectations depend on stdout being a terminal.
    let cases: [(&[&str], [&str; 4]); 4] = [
        // The color escapes wrapped around a name are not part of it,
        (&["--quoting-style=literal", "--color=always"], literal),
        // neither is the indicator character appended by -F,
        (&["--quoting-style=literal", "-F", "--color=never"], literal),
        (
            &["--quoting-style=literal", "-F", "--color=always"],
            literal,
        ),
        // nor the space padding unquoted names to align with quoted ones.
        (&["--quoting-style=shell-escape"], quoted),
    ];

    for (args, expected) in cases {
        let result = scene
            .ucmd()
            .arg("--dired")
            .arg("-l")
            .args(args)
            .arg("d")
            .succeeds();
        assert_eq!(dired_names(result.stdout_str()), expected, "with {args:?}");
    }
}

#[test]
fn test_ls_dired_leading_info_offsets() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("bay");
    at.touch("bay/quill");
    at.touch("bay/parchment");

    // -i and -s prepend an inode / block-size column to every long line; those
    // bytes shift the names and must be reflected in the //DIRED// offsets.
    for args in [&["-i"][..], &["-s"][..], &["-i", "-s"][..]] {
        let result = scene
            .ucmd()
            .arg("--dired")
            .arg("-l")
            .arg("--quoting-style=literal")
            .args(args)
            .arg("bay")
            .succeeds();
        assert_eq!(
            dired_names(result.stdout_str()),
            ["parchment", "quill"],
            "with {args:?}"
        );
    }
}

#[test]
fn test_ls_dired_normal_style_offsets() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("d");
    at.touch("d/note");
    at.mkdir("d/box");

    // A `no` style makes ls emit a reset before the very first line; those
    // bytes count towards the //DIRED// offsets like any other output.
    let result = scene
        .ucmd()
        .env("LS_COLORS", "no=35:di=36")
        .arg("--dired")
        .arg("-l")
        .arg("--quoting-style=literal")
        .arg("--color=always")
        .arg("d")
        .succeeds();

    assert!(result.stdout_str().starts_with("\x1b["));
    assert_eq!(dired_names(result.stdout_str()), ["box", "note"]);
}

#[test]
fn test_ls_dired_complex() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("d");
    at.mkdir("d/d");
    at.touch("d/a1");
    at.touch("d/a22");
    at.touch("d/a333");
    at.touch("d/a4444");

    let mut cmd = scene.ucmd();
    cmd.arg("--dired").arg("-l").arg("d");
    let result = cmd.succeeds();

    // Number of blocks. We run this test only if the default size of a newly created directory is
    // 4096 bytes to prevent it from failing where this is not the case (e.g. using tmpfs for /tmp).
    #[cfg(target_os = "linux")]
    if at.metadata("d/d").len() == 4096 {
        result.stdout_contains("  total 4");
    }

    let output = result.stdout_str().to_string();
    println!("Output:\n{output}");

    let dired_line = output
        .lines()
        .find(|&line| line.starts_with("//DIRED//"))
        .unwrap();
    let positions: Vec<usize> = dired_line
        .split_whitespace()
        .skip(1)
        .map(|s| s.parse().unwrap())
        .collect();
    println!("{positions:?}");
    println!("Parsed byte positions: {positions:?}");
    assert_eq!(positions.len() % 2, 0); // Ensure there's an even number of positions

    let filenames: Vec<String> = positions
        .chunks(2)
        .map(|chunk| {
            let start_pos = chunk[0];
            let end_pos = chunk[1];
            let filename = String::from_utf8(output.as_bytes()[start_pos..end_pos].to_vec())
                .unwrap()
                .trim()
                .to_string();
            println!("Extracted filename: {filename}");
            filename
        })
        .collect();

    println!("Extracted filenames: {filenames:?}");
    assert_eq!(filenames, vec!["a1", "a22", "a333", "a4444", "d"]);
}

#[test]
fn test_ls_subdired_complex() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("dir1");
    at.mkdir("dir1/d");
    at.mkdir("dir1/c2");
    at.touch("dir1/a1");
    at.touch("dir1/a22");
    at.touch("dir1/a333");
    at.touch("dir1/c2/a4444");

    let mut cmd = scene.ucmd();
    cmd.arg("--dired").arg("-l").arg("-R").arg("dir1");
    let result = cmd.succeeds();

    let output = result.stdout_str().to_string();
    println!("Output:\n{output}");

    let dired_line = output
        .lines()
        .find(|&line| line.starts_with("//SUBDIRED//"))
        .unwrap();
    let positions: Vec<usize> = dired_line
        .split_whitespace()
        .skip(1)
        .map(|s| s.parse().unwrap())
        .collect();
    println!("Parsed byte positions: {positions:?}");
    assert_eq!(positions.len() % 2, 0); // Ensure there's an even number of positions

    let dirnames: Vec<String> = positions
        .chunks(2)
        .map(|chunk| {
            let start_pos = chunk[0];
            let end_pos = chunk[1];
            let dirname =
                String::from_utf8(output.as_bytes()[start_pos..end_pos].to_vec()).unwrap();
            println!("Extracted dirname: {dirname}");
            dirname
        })
        .collect();

    println!("Extracted dirnames: {dirnames:?}");
    #[cfg(unix)]
    assert_eq!(dirnames, vec!["dir1", "dir1/c2", "dir1/d"]);
    #[cfg(windows)]
    assert_eq!(dirnames, vec!["dir1", "dir1\\c2", "dir1\\d"]);
}

#[test]
fn test_ls_cf_output_should_be_delimited_by_tab() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("e");
    at.mkdir("e/a2345");
    at.mkdir("e/b");

    ucmd.args(&["-CF", "e"])
        .succeeds()
        .stdout_is("a2345/\tb/\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoBlockSizeSupport)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_posixly_correct_and_block_size_env_vars() {
    let scene = TestScenario::new(util_name!());

    scene.fixtures.write_bytes("file", &[0; 1024]);
    let blocks = scene.fixtures.metadata("file").blocks();
    let expected_blocks = format!("total {blocks}");

    scene
        .ucmd()
        .arg("-l")
        .succeeds()
        .stdout_contains_line(format!("total {}", blocks.div_ceil(2)))
        .stdout_contains(" 1024 ");

    scene
        .ucmd()
        .arg("-l")
        .env("POSIXLY_CORRECT", "some_value")
        .succeeds()
        .stdout_contains_line(&expected_blocks)
        .stdout_contains(" 1024 ");

    scene
        .ucmd()
        .arg("-l")
        .env("LS_BLOCK_SIZE", "512")
        .succeeds()
        .stdout_contains_line(&expected_blocks)
        .stdout_contains(" 2 ");

    scene
        .ucmd()
        .arg("-l")
        .env("BLOCK_SIZE", "512")
        .succeeds()
        .stdout_contains_line(&expected_blocks)
        .stdout_contains(" 2 ");

    scene
        .ucmd()
        .arg("-l")
        .env("BLOCKSIZE", "512")
        .succeeds()
        .stdout_contains_line(&expected_blocks)
        .stdout_contains(" 1024 ");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoBlockSizeSupport)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_posixly_correct_and_block_size_env_vars_with_k() {
    let scene = TestScenario::new(util_name!());

    scene.fixtures.write_bytes("file", &[0; 1024]);
    let blocks = scene.fixtures.metadata("file").blocks();
    let expected_total = format!("total {}", blocks.div_ceil(2));

    scene
        .ucmd()
        .arg("-l")
        .arg("-k")
        .env("POSIXLY_CORRECT", "some_value")
        .succeeds()
        .stdout_contains_line(&expected_total)
        .stdout_contains(" 1024 ");

    scene
        .ucmd()
        .arg("-l")
        .arg("-k")
        .env("LS_BLOCK_SIZE", "512")
        .succeeds()
        .stdout_contains_line(&expected_total)
        .stdout_contains(" 2 ");

    scene
        .ucmd()
        .arg("-l")
        .arg("-k")
        .env("BLOCK_SIZE", "512")
        .succeeds()
        .stdout_contains_line(&expected_total)
        .stdout_contains(" 2 ");

    scene
        .ucmd()
        .arg("-l")
        .arg("-k")
        .env("BLOCKSIZE", "512")
        .succeeds()
        .stdout_contains_line(&expected_total)
        .stdout_contains(" 1024 ");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoBlockSizeSupport)]
#[test]
fn test_ls_block_size_rounds_up() {
    // A block that is only partly used still occupies a whole block, so
    // scaling an allocation to the block size rounds up.
    use std::os::unix::fs::MetadataExt;

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    for name in ["dir/a", "dir/b", "dir/c"] {
        at.write(name, "x");
    }

    let allocated: Vec<u64> = ["dir/a", "dir/b", "dir/c"]
        .iter()
        .map(|name| at.metadata(name).blocks() * 512)
        .collect();
    // An allocation that is a whole number of blocks, or none at all, cannot
    // tell rounding up from rounding down.
    if allocated
        .iter()
        .any(|bytes| bytes == &0 || bytes % 1000 == 0)
    {
        return;
    }
    let sizes: Vec<u64> = allocated.iter().map(|bytes| bytes.div_ceil(1000)).collect();
    let total = allocated.iter().sum::<u64>().div_ceil(1000);

    ucmd.arg("-s")
        .arg("--block-size=1000")
        .arg("dir")
        .succeeds()
        .stdout_is(format!(
            "total {total}\n{} a\n{} b\n{} c\n",
            sizes[0], sizes[1], sizes[2]
        ));
}

#[test]
fn test_ls_invalid_block_size() {
    new_ucmd!()
        .arg("--block-size=invalid")
        .fails_with_code(2)
        .no_stdout()
        .stderr_is("ls: invalid --block-size argument 'invalid'\n");

    new_ucmd!()
        .arg("--block-size=0")
        .fails_with_code(2)
        .no_stdout()
        .stderr_is("ls: invalid --block-size argument '0'\n");
}

#[test]
fn test_ls_block_size_locale_grouping() {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.write("big", &"x".repeat(123_456));
    ts.fixtures.write("small", "abc");

    let out = ts
        .ucmd()
        .arg("-l")
        .arg("--block-size='1")
        .env("LC_ALL", "fr_FR.UTF-8")
        .succeeds()
        .stdout_move_str();
    assert!(out.contains(" 123\u{202f}456 "), "{out}");
    assert!(out.contains("       3 "), "{out}");

    ts.ucmd()
        .arg("-l")
        .arg("--block-size='1")
        .arg("big")
        .env("LC_ALL", "C")
        .succeeds()
        .stdout_contains(" 123456 ");

    new_ucmd!()
        .arg("--block-size='")
        .fails_with_code(2)
        .stderr_contains("invalid --block-size argument");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoBlockSizeSupport)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_ls_invalid_block_size_in_env_var() {
    let scene = TestScenario::new(util_name!());

    scene.fixtures.write_bytes("file", &[0; 1024]);
    let blocks = scene.fixtures.metadata("file").blocks();
    let expected_total = format!("total {}", blocks.div_ceil(2));

    scene
        .ucmd()
        .arg("-og")
        .env("LS_BLOCK_SIZE", "invalid")
        .succeeds()
        .stdout_contains_line(&expected_total)
        .stdout_contains(" 1 1 "); // hardlink count + file size

    scene
        .ucmd()
        .arg("-og")
        .env("BLOCK_SIZE", "invalid")
        .succeeds()
        .stdout_contains_line(&expected_total)
        .stdout_contains(" 1 1 "); // hardlink count + file size

    scene
        .ucmd()
        .arg("-og")
        .env("BLOCKSIZE", "invalid")
        .succeeds()
        .stdout_contains_line(&expected_total)
        .stdout_contains(" 1024 ");

    scene
        .ucmd()
        .arg("-og")
        .env("BLOCKSIZE", "0")
        .succeeds()
        .stdout_contains_line(&expected_total)
        .stdout_contains(" 1024 ");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoBlockSizeSupport)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_ls_block_size_override() {
    let scene = TestScenario::new(util_name!());

    scene.fixtures.write_bytes("file", &[0; 1024]);
    let blocks = scene.fixtures.metadata("file").blocks();
    let expected_blocks = format!("total {blocks}");
    // Catch formatter regressions on filesystems with the usual 4 KiB allocation.
    let (expected_human, expected_si) = if blocks == 8 {
        ("total 4.0K".to_owned(), "total 4.1k".to_owned())
    } else {
        (
            format!("total {}", human_readable(blocks * 512, SizeFormat::Binary)),
            format!(
                "total {}",
                human_readable(blocks * 512, SizeFormat::Decimal)
            ),
        )
    };

    // --si "wins"
    scene
        .ucmd()
        .arg("-s")
        .arg("--block-size=512")
        .arg("--si")
        .succeeds()
        .stdout_contains_line(&expected_si);

    // --block-size "wins"
    scene
        .ucmd()
        .arg("-s")
        .arg("--si")
        .arg("--block-size=512")
        .succeeds()
        .stdout_contains_line(&expected_blocks);

    // --human-readable "wins"
    scene
        .ucmd()
        .arg("-s")
        .arg("--block-size=512")
        .arg("--human-readable")
        .succeeds()
        .stdout_contains_line(&expected_human);

    // --block-size "wins"
    scene
        .ucmd()
        .arg("-s")
        .arg("--human-readable")
        .arg("--block-size=512")
        .succeeds()
        .stdout_contains_line(&expected_blocks);
}

#[cfg(unix)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_ls_block_size_si_file_size() {
    // Verify --si and --block-size interaction for file size display in -l
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write_bytes("file", &[0u8; 1024]);

    // --si last: file size shown as human-readable SI
    scene
        .ucmd()
        .arg("-l")
        .arg("--block-size=512")
        .arg("--si")
        .succeeds()
        .stdout_contains("1.1k");

    // --block-size last: file size shown in 512-byte blocks
    scene
        .ucmd()
        .arg("-l")
        .arg("--si")
        .arg("--block-size=512")
        .succeeds()
        .stdout_contains(" 2 ");

    // --human-readable last: file size shown as human-readable IEC
    scene
        .ucmd()
        .arg("-l")
        .arg("--block-size=512")
        .arg("--human-readable")
        .succeeds()
        .stdout_contains("1.0K");

    // --block-size last: file size shown in 512-byte blocks
    scene
        .ucmd()
        .arg("-l")
        .arg("--human-readable")
        .arg("--block-size=512")
        .succeeds()
        .stdout_contains(" 2 ");
}

#[test]
fn test_ls_block_size_override_self() {
    new_ucmd!()
        .arg("--block-size=512")
        .arg("--block-size=512")
        .succeeds();

    new_ucmd!()
        .arg("--human-readable")
        .arg("--human-readable")
        .succeeds();

    new_ucmd!().arg("--si").arg("--si").succeeds();
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_ls_hyperlink() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file = "a.txt";

    at.touch(file);

    let path = at.root_dir_resolved();
    let separator = std::path::MAIN_SEPARATOR_STR;

    let result = scene.ucmd().arg("--hyperlink").succeeds();
    assert!(result.stdout_str().contains("\x1b]8;;file://"));
    assert!(result.stdout_str().contains(&format!(
        "{path}{separator}{file}\x1b\\{file}\x1b]8;;\x1b\\"
    )));

    let result = scene.ucmd().arg("--hyperlink=always").succeeds();
    assert!(result.stdout_str().contains("\x1b]8;;file://"));
    assert!(result.stdout_str().contains(&format!(
        "{path}{separator}{file}\x1b\\{file}\x1b]8;;\x1b\\"
    )));

    for argument in [
        "--hyperlink=never",
        "--hyperlink=neve", // spell-checker:disable-line
        "--hyperlink=ne",
        "--hyperlink=n",
    ] {
        scene
            .ucmd()
            .arg(argument)
            .succeeds()
            .stdout_is(format!("{file}\n"));
    }
}

// spell-checker:disable
#[test]
fn test_ls_hyperlink_encode_link() {
    let (at, mut ucmd) = at_and_ucmd!();

    #[cfg(not(windows))]
    {
        at.touch("back\\slash");
        at.touch("ques?tion");
    }
    at.touch("encoded%3Fquestion");
    at.touch("sp ace");

    let result = ucmd.arg("--hyperlink").succeeds();
    #[cfg(not(windows))]
    {
        assert!(
            result
                .stdout_str()
                .contains("back%5cslash\x1b\\back\\slash\x1b]8;;\x1b\\")
        );
        assert!(
            result
                .stdout_str()
                .contains("ques%3ftion\x1b\\ques?tion\x1b]8;;\x1b\\")
        );
    }
    assert!(
        result
            .stdout_str()
            .contains("encoded%253Fquestion\x1b\\encoded%3Fquestion\x1b]8;;\x1b\\")
    );
    assert!(
        result
            .stdout_str()
            .contains("sp%20ace\x1b\\sp ace\x1b]8;;\x1b\\")
    );
}
// spell-checker:enable

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_ls_hyperlink_dirs() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir_a = "a";
    let dir_b = "b";

    at.mkdir(dir_a);
    at.mkdir(dir_b);

    let path = at.root_dir_resolved();
    let separator = std::path::MAIN_SEPARATOR_STR;

    let result = scene
        .ucmd()
        .arg("--hyperlink")
        .arg(dir_a)
        .arg(dir_b)
        .succeeds();

    assert!(result.stdout_str().contains("\x1b]8;;file://"));
    assert!(
        result
            .stdout_str()
            .lines()
            .next()
            .unwrap()
            .contains(&format!(
                "{path}{separator}{dir_a}\x1b\\{dir_a}\x1b]8;;\x1b\\:"
            ))
    );
    assert_eq!(result.stdout_str().lines().nth(1).unwrap(), "");
    assert!(
        result
            .stdout_str()
            .lines()
            .nth(2)
            .unwrap()
            .contains(&format!(
                "{path}{separator}{dir_b}\x1b\\{dir_b}\x1b]8;;\x1b\\:"
            ))
    );
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_ls_hyperlink_recursive_dirs() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let path = at.root_dir_resolved();
    let separator = std::path::MAIN_SEPARATOR_STR;

    let dir_a = "a";
    let dir_b = "b";
    at.mkdir(dir_a);
    at.mkdir(format!("{dir_a}/{dir_b}"));

    let result = scene
        .ucmd()
        .arg("--hyperlink")
        .arg("--recursive")
        .arg(dir_a)
        .succeeds();

    macro_rules! assert_hyperlink {
        ($line:expr, $expected:expr) => {
            assert!(matches!($line, Some(l) if l.starts_with("\x1b]8;;file://") && l.ends_with($expected)));
        };
    }

    let mut lines = result.stdout_str().lines();
    assert_hyperlink!(
        lines.next(),
        &format!("{path}{separator}{dir_a}\x1b\\{dir_a}\x1b]8;;\x1b\\:")
    );
    assert_hyperlink!(
        lines.next(),
        &format!("{path}{separator}{dir_a}{separator}{dir_b}\x1b\\{dir_b}\x1b]8;;\x1b\\")
    );
    assert!(matches!(lines.next(), Some(l) if l.is_empty()));
    assert_hyperlink!(
        lines.next(),
        &format!(
            "{path}{separator}{dir_a}{separator}{dir_b}\x1b\\{dir_a}{separator}{dir_b}\x1b]8;;\x1b\\:"
        )
    );
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_hyperlink_symlink_target_handling() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("target_dir");
    at.touch("target_file.txt");
    at.symlink_file("target_file.txt", "link_to_file");
    at.symlink_dir("target_dir", "link_to_dir");
    at.symlink_file("nonexistent", "link_to_missing");

    let result = scene
        .ucmd()
        .args(&["-l", "--hyperlink", "--color", "--file-type"])
        .succeeds();
    let output = result.stdout_str();

    assert!(output.contains("\x1b]8;;file://"));
    assert!(!output.contains('\x07'));
    assert!(output.contains("\x1b\\"));

    let file_link_line = output
        .lines()
        .find(|line| line.contains("link_to_file"))
        .unwrap();
    assert!(file_link_line.contains(" -> "));
    let target_part = file_link_line.split(" -> ").nth(1).unwrap();
    assert!(target_part.starts_with("\x1b]8;;file://"));
    assert!(target_part.contains("target_file.txt\x1b\\"));
    assert!(target_part.ends_with("target_file.txt\x1b]8;;\x1b\\"));
    assert!(!target_part.contains("\x1b["));
    assert!(!target_part.ends_with("\x1b[K"));

    let dir_link_line = output
        .lines()
        .find(|line| line.contains("link_to_dir"))
        .unwrap();
    assert!(dir_link_line.contains(" -> "));
    let target_part = dir_link_line.split(" -> ").nth(1).unwrap();
    assert!(target_part.contains("\x1b["));

    let missing_link_line = output
        .lines()
        .find(|line| line.contains("link_to_missing"))
        .unwrap();
    assert!(missing_link_line.contains(" -> "));
    let missing_target_part = missing_link_line.split(" -> ").nth(1).unwrap();
    assert!(missing_target_part.contains("\x1b["));
    #[cfg(unix)]
    assert!(missing_target_part.contains("/nonexistent\x1b\\"));
}

#[test]
fn test_ls_hyperlink_utf8_encoding() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("café.txt");
    #[cfg(not(windows))]
    at.touch("file:with:colons.txt");
    #[cfg(windows)]
    at.touch("file-with-colons.txt");
    at.touch("file with spaces.txt");

    let result = scene.ucmd().args(&["--hyperlink"]).succeeds();
    let output = result.stdout_str();

    assert!(output.contains("caf%c3%a9.txt"));
    #[cfg(not(windows))]
    assert!(output.contains("file%3awith%3acolons.txt"));
    #[cfg(windows)]
    assert!(output.contains("file-with-colons.txt"));
    assert!(output.contains("file%20with%20spaces.txt"));

    let hyperlink_count = output.matches("\x1b]8;;file://").count();
    let terminator_count = output.matches("\x1b\\").count();
    assert_eq!(terminator_count, hyperlink_count * 2);
}

#[test]
fn test_ls_color_do_not_reset() {
    let scene: TestScenario = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("example");
    at.mkdir("example/a");
    at.mkdir("example/b");

    let result = scene
        .ucmd()
        .arg("--color=always")
        .arg("example/")
        .succeeds();
    // the second color code should not have a reset
    assert_eq!(
        result.stdout_str().escape_default().to_string(),
        "\\u{1b}[0m\\u{1b}[01;34ma\\u{1b}[0m\\n\\u{1b}[01;34mb\\u{1b}[0m\\n"
    );
}

#[cfg(all(unix, feature = "chmod"))]
#[test]
fn test_term_colorterm() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("exe");
    scene.ccmd("chmod").arg("+x").arg("exe").succeeds();

    // Should show colors
    let result = scene
        .ucmd()
        .arg("--color=always")
        .env("LS_COLORS", "")
        .env("TERM", "")
        .succeeds();
    assert_eq!(
        result.stdout_str().trim().escape_default().to_string(),
        "\\u{1b}[0m\\u{1b}[01;32mexe\\u{1b}[0m"
    );

    // Should show colors
    let result = scene
        .ucmd()
        .arg("--color=always")
        .env("LS_COLORS", "")
        .env("COLORTERM", "")
        .succeeds();
    assert_eq!(
        result.stdout_str().trim().escape_default().to_string(),
        "\\u{1b}[0m\\u{1b}[01;32mexe\\u{1b}[0m"
    );

    // No colors
    let result = scene
        .ucmd()
        .arg("--color=always")
        .env("LS_COLORS", "")
        .env("TERM", "")
        .env("COLORTERM", "")
        .succeeds();
    assert_eq!(
        result.stdout_str().trim().escape_default().to_string(),
        "exe"
    );

    // No colors
    let result = scene
        .ucmd()
        .arg("--color=always")
        .env("LS_COLORS", "")
        .env("TERM", "dumb")
        .env("COLORTERM", "")
        .succeeds();
    assert_eq!(
        result.stdout_str().trim().escape_default().to_string(),
        "exe"
    );
}

#[cfg(all(unix, not(target_vendor = "apple")))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_acl_display() {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("with_acl");
    let path_with_acl = at.plus_as_string("with_acl");
    at.mkdir("without_acl");

    // calling the command directly. xattr requires some dev packages to be installed
    // and it adds a complex dependency just for a test
    match Command::new("setfacl")
        .args(["-d", "-m", "group::rwx", &path_with_acl])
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

    // Expected output (we just look for `+` presence and absence in the first column):
    // ...
    // drwxr-xr-x+  2 user group   40 Apr 21 12:44 with_acl
    // drwxr-xr-x  2 user group   40 Apr 21 12:44 without_acl
    let re_with_acl = Regex::new(r"[a-z-]*\+ .*with_acl").unwrap();
    let re_without_acl = Regex::new(r"[a-z-]* .*without_acl").unwrap();

    scene
        .ucmd()
        .args(&["-la", &at.as_string()])
        .succeeds()
        .stdout_matches(&re_with_acl)
        .stdout_matches(&re_without_acl);

    // Verify that it also works if the current dir is different from the ucmd temporary dir
    scene
        .ucmd()
        .current_dir("/")
        .args(&["-la", &at.as_string()])
        .succeeds()
        .stdout_matches(&re_with_acl)
        .stdout_matches(&re_without_acl);
}

// A non-ACL xattr alone must not mark a file `+`.
#[cfg(all(unix, not(target_vendor = "apple")))]
#[test]
fn test_user_xattr_is_not_acl() {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("with_xattr");

    match Command::new("setfattr")
        .args([
            "-n",
            "user.test",
            "-v",
            "1",
            &at.plus_as_string("with_xattr"),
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

    let re_no_acl = Regex::new(r"(?m)^-[rwx-]{9}[ .]? +\d+ .*with_xattr$").unwrap();
    scene
        .ucmd()
        .args(&["-l", "with_xattr"])
        .succeeds()
        .stdout_matches(&re_no_acl);
}

// On macOS the ACL is not an xattr, and most files carry xattrs anyway, so
// `+` comes from the ACL API (#15273).
#[cfg(target_os = "macos")]
#[uutests::wasi_ignore(AclXattrPreservationFails)]
#[test]
fn test_acl_display_macos() {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("with_acl");
    at.touch("without_acl");

    let status = Command::new("chmod")
        .args(["+a", "everyone allow read", &at.plus_as_string("with_acl")])
        .status()
        .unwrap();
    assert!(status.success(), "chmod +a failed");

    let re_with_acl = Regex::new(r"(?m)^-[rwx-]{9}\+ .*with_acl$").unwrap();
    let re_without_acl = Regex::new(r"(?m)^-[rwx-]{9} .*without_acl$").unwrap();
    scene
        .ucmd()
        .args(&["-l", "with_acl", "without_acl"])
        .succeeds()
        .stdout_matches(&re_with_acl)
        .stdout_matches(&re_without_acl);
}

// Regression test for https://github.com/uutils/coreutils/issues/10980
// Each file with an ACL must not inflate the link-count column width.
#[cfg(all(unix, not(target_vendor = "apple")))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_acl_padding_not_inflated() {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let uid = rustix::process::getuid().as_raw();
    let names = ["file1", "file2", "file3", "file4", "file5"];
    for name in &names {
        at.touch(name);
        let status = Command::new("setfacl")
            .args(["-m", &format!("u:{uid}:rw"), &at.plus_as_string(name)])
            .status()
            .map(|s| s.code());
        if !matches!(status, Ok(Some(0))) {
            println!("test skipped: setfacl failed");
            return;
        }
    }

    let out = scene
        .ucmd()
        .current_dir(at.as_string())
        .arg("-l")
        .succeeds()
        .stdout_move_str();

    // Each line with an ACL file should look like:
    //   -rw-------+ 1 user group 0 <date> fileN
    // i.e. single space between the `+` and the link count `1`.
    // The bug inflates that gap to one extra space per ACL file.
    let mut checked = 0;
    for line in out.lines() {
        if line.starts_with('-') && line.contains('+') {
            let after_plus = line.split('+').nth(1).unwrap();
            let leading_spaces = after_plus.len() - after_plus.trim_start().len();
            assert_eq!(
                leading_spaces, 1,
                "expected exactly 1 space between '+' and link count, got {leading_spaces} in line: {line:?}"
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "no ACL lines were validated");
}

// Make sure that "ls --color" correctly applies color "normal" to text and
// files. Specifically, it should use the NORMAL setting to format non-file name
// output and file names that don't have a designated color (unless the FILE
// setting is also configured).
#[cfg(unix)]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(feature = "selinux"))]
// Disabled on the SELinux runner for now
fn test_ls_color_norm() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("exe");
    at.set_mode("exe", 0o755);
    at.touch("no_color");
    at.set_mode("no_color", 0o444);
    let colors = "no=7:ex=01;32";
    let strip = |input: &str| {
        let re = Regex::new(r"-r.*norm").unwrap();
        re.replace_all(input, "norm").to_string()
    };

    //  Uncolored file names should inherit NORMAL attributes.
    let expected = "\x1b[0m\x1b[07mnorm \x1b[0m\x1b[01;32mexe\x1b[0m\n\x1b[07mnorm no_color\x1b[0m"; // spell-checker:disable-line
    scene
        .ucmd()
        .env("LS_COLORS", colors)
        .env("TIME_STYLE", "+norm")
        .arg("-gGU")
        .arg("--color")
        .arg("exe")
        .arg("no_color")
        .succeeds()
        .stdout_str_apply(strip)
        .stdout_contains(expected);

    let expected = "\x1b[0m\x1b[07m\x1b[0m\x1b[01;32mexe\x1b[0m  \x1b[07mno_color\x1b[0m\n"; // spell-checker:disable-line
    scene
        .ucmd()
        .env("LS_COLORS", colors)
        .env("TIME_STYLE", "+norm")
        .arg("-xU")
        .arg("--color")
        .arg("exe")
        .arg("no_color")
        .succeeds()
        .stdout_contains(expected);

    let expected =
        "\x1b[0m\x1b[07mnorm no_color\x1b[0m\n\x1b[07mnorm \x1b[0m\x1b[01;32mexe\x1b[0m\n"; // spell-checker:disable-line

    scene
        .ucmd()
        .env("LS_COLORS", colors)
        .env("TIME_STYLE", "+norm")
        .arg("-gGU")
        .arg("--color")
        .arg("no_color")
        .arg("exe")
        .succeeds()
        .stdout_str_apply(strip)
        .stdout_contains(expected);

    let expected = "\x1b[0m\x1b[07mno_color\x1b[0m  \x1b[07m\x1b[0m\x1b[01;32mexe\x1b[0m"; // spell-checker:disable-line
    scene
        .ucmd()
        .env("LS_COLORS", colors)
        .env("TIME_STYLE", "+norm")
        .arg("-xU")
        .arg("--color")
        .arg("no_color")
        .arg("exe")
        .succeeds()
        .stdout_contains(expected);

    //  NORMAL does not override FILE
    let expected = "\x1b[0m\x1b[07mnorm \x1b[0m\x1b[01mno_color\x1b[0m\n\x1b[07mnorm \x1b[0m\x1b[01;32mexe\x1b[0m\n"; // spell-checker:disable-line
    scene
        .ucmd()
        .env("LS_COLORS", format!("{colors}:fi=1"))
        .env("TIME_STYLE", "+norm")
        .arg("-gGU")
        .arg("--color")
        .arg("no_color")
        .arg("exe")
        .succeeds()
        .stdout_str_apply(strip)
        .stdout_contains(expected);

    // uncolored ordinary files that do _not_ inherit from NORMAL.
    let expected =
        "\x1b[0m\x1b[07mnorm \x1b[0mno_color\x1b[0m\n\x1b[07mnorm \x1b[0m\x1b[01;32mexe\x1b[0m\n"; // spell-checker:disable-line
    scene
        .ucmd()
        .env("LS_COLORS", format!("{colors}:fi="))
        .env("TIME_STYLE", "+norm")
        .arg("-gGU")
        .arg("--color")
        .arg("no_color")
        .arg("exe")
        .succeeds()
        .stdout_str_apply(strip)
        .stdout_contains(expected);

    let expected =
        "\x1b[0m\x1b[07mnorm \x1b[0mno_color\x1b[0m\n\x1b[07mnorm \x1b[0m\x1b[01;32mexe\x1b[0m\n"; // spell-checker:disable-line
    scene
        .ucmd()
        .env("LS_COLORS", format!("{colors}:fi=0"))
        .env("TIME_STYLE", "+norm")
        .arg("-gGU")
        .arg("--color")
        .arg("no_color")
        .arg("exe")
        .succeeds()
        .stdout_str_apply(strip)
        .stdout_contains(expected);

    //  commas (-m), indicator chars (-F) and the "total" line, do not currently
    //  use NORMAL attributes
    let expected = "\x1b[0m\x1b[07mno_color\x1b[0m, \x1b[07m\x1b[0m\x1b[01;32mexe\x1b[0m\n"; // spell-checker:disable-line
    scene
        .ucmd()
        .env("LS_COLORS", colors)
        .env("TIME_STYLE", "+norm")
        .arg("-mU")
        .arg("--color")
        .arg("no_color")
        .arg("exe")
        .succeeds()
        .stdout_contains(expected);
}

// A style that renders to an empty ANSI sequence, such as the default
// foreground color, used to make `ls --color` panic while stripping the
// trailing reset from the style code.
#[test]
fn test_ls_color_empty_style() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("f");

    scene
        .ucmd()
        .env("LS_COLORS", "no=39")
        .arg("--color=always")
        .arg("f")
        .succeeds()
        .stdout_only("\u{1b}[0mf\u{1b}[0m\n");
}

#[test]
fn test_ls_bad_ls_colors_is_an_error_not_a_warning() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("marker");

    // A stray entry without '=' makes the whole variable unparsable; the
    // diagnostic is an error, so it must not carry a "warning: " prefix.
    scene
        .ucmd()
        .env("LS_COLORS", "di=1;35:stray")
        .arg("--color=always")
        .arg("marker")
        .succeeds()
        .stdout_is("marker\n")
        .stderr_is("ls: unparsable value for LS_COLORS environment variable\n");

    scene
        .ucmd()
        .env("LS_COLORS", "qq=1;35:stray")
        .arg("--color=always")
        .arg("marker")
        .succeeds()
        .stdout_is("marker\n")
        .stderr_is(
            "ls: unrecognized prefix: 'qq'\nls: unparsable value for LS_COLORS environment variable\n",
        );
}

#[test]
fn test_ls_color_clear_to_eol() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    // we create file with a long name
    at.touch("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz.foo");
    let result = scene
        .ucmd()
        .env("TERM", "xterm")
        // set the columns to something small so that the text would wrap around
        .env("COLUMNS", "80")
        // set the background to green and text to red
        .env("LS_COLORS", "*.foo=0;31;42")
        .env("TIME_STYLE", "+T")
        .arg("-og")
        .arg("--color")
        .arg("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz.foo")
        .succeeds();
    // check that the wrapped name contains clear to end of line code
    // spell-checker:disable-next-line
    result.stdout_contains("\x1b[0m\x1b[31;42mzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz.foo\x1b[0m\x1b[K");
}

#[test]
fn test_suffix_case_sensitivity() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("img1.jpg");
    at.touch("IMG2.JPG");
    at.touch("img3.JpG");
    at.touch("file1.z");
    at.touch("file2.Z");

    // *.jpg is specified only once so any suffix that has .jpg should match
    // without caring about the letter case
    let result = scene
        .ucmd()
        .env("LS_COLORS", "*.jpg=01;35:*.Z=01;31")
        .arg("-U1")
        .arg("--color=always")
        .arg("img1.jpg")
        .arg("IMG2.JPG")
        .arg("file1.z")
        .arg("file2.Z")
        .succeeds();
    result.stdout_contains(
        // spell-checker:disable
        "\x1b[0m\x1b[01;35mimg1.jpg\x1b[0m\n\
                \x1b[01;35mIMG2.JPG\x1b[0m\n\
                \x1b[01;31mfile1.z\x1b[0m\n\
                \x1b[01;31mfile2.Z\x1b[0m",
        // spell-checker:enable
    );

    // *.jpg is specified more than once with different cases and style, so
    // case should matter here
    let result = scene
        .ucmd()
        .env("LS_COLORS", "*.jpg=01;35:*.JPG=01;35;46")
        .arg("-U1")
        .arg("--color=always")
        .arg("img1.jpg")
        .arg("IMG2.JPG")
        .arg("img3.JpG")
        .succeeds();
    result.stdout_contains(
        // spell-checker:disable
        "\x1b[0m\x1b[01;35mimg1.jpg\x1b[0m\n\
                \x1b[01;35;46mIMG2.JPG\x1b[0m\n\
                img3.JpG",
        // spell-checker:enable
    );

    // *.jpg is specified more than once with different cases but style is same, so
    // case can ignored
    let result = scene
        .ucmd()
        .env("LS_COLORS", "*.jpg=01;35:*.JPG=01;35")
        .arg("-U1")
        .arg("--color=always")
        .arg("img1.jpg")
        .arg("IMG2.JPG")
        .arg("img3.JpG")
        .succeeds();
    result.stdout_contains(
        // spell-checker:disable
        "\x1b[0m\x1b[01;35mimg1.jpg\x1b[0m\n\
                \x1b[01;35mIMG2.JPG\x1b[0m\n\
                \x1b[01;35mimg3.JpG\x1b[0m",
        // spell-checker:enable
    );

    // last *.jpg gets more priority resulting in same style across
    // different cases specified, so case can ignored
    let result = scene
        .ucmd()
        .env("LS_COLORS", "*.jpg=01;35:*.jpg=01;35;46:*.JPG=01;35;46")
        .arg("-U1")
        .arg("--color=always")
        .arg("img1.jpg")
        .arg("IMG2.JPG")
        .arg("img3.JpG")
        .succeeds();
    result.stdout_contains(
        // spell-checker:disable
        "\x1b[0m\x1b[01;35;46mimg1.jpg\x1b[0m\n\
                \x1b[01;35;46mIMG2.JPG\x1b[0m\n\
                \x1b[01;35;46mimg3.JpG\x1b[0m",
        // spell-checker:enable
    );

    // last *.jpg gets more priority resulting in different style across
    // different cases specified, so case matters
    let result = scene
        .ucmd()
        .env("LS_COLORS", "*.jpg=01;35;46:*.jpg=01;35:*.JPG=01;35;46")
        .arg("-U1")
        .arg("--color=always")
        .arg("img1.jpg")
        .arg("IMG2.JPG")
        .arg("img3.JpG")
        .succeeds();
    result.stdout_contains(
        // spell-checker:disable
        "\x1b[0m\x1b[01;35mimg1.jpg\x1b[0m\n\
                \x1b[01;35;46mIMG2.JPG\x1b[0m\n\
                img3.JpG",
        // spell-checker:enable
    );
}

#[cfg(all(unix, target_os = "linux"))]
#[test]
fn test_ls_capabilities() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Test must be run as root (or with `sudo -E`)
    // fakeroot setcap cap_net_bind_service=ep /tmp/file_name
    // doesn't trigger an error and fails silently
    if scene.cmd("whoami").run().stdout_str() != "root\n" {
        return;
    }
    at.mkdir("test");
    at.mkdir("test/dir");
    at.touch("test/cap_pos.txt");
    at.touch("test/dir/cap_neg.txt");
    at.touch("test/dir/cap_pos.txt");

    let files = ["test/cap_pos.txt", "test/dir/cap_pos.txt"];
    for file in &files {
        scene
            .cmd("sudo")
            .args(&[
                "-E",
                "--non-interactive",
                "setcap",
                "cap_net_bind_service=ep",
                at.plus(file).to_str().unwrap(),
            ])
            .succeeds();
    }

    let ls_colors = "di=:ca=30;41";

    scene
        .ucmd()
        .env("LS_COLORS", ls_colors)
        .arg("--color=always")
        .arg("test/cap_pos.txt")
        .arg("test/dir")
        .succeeds()
        .stdout_contains("\x1b[30;41mtest/cap_pos.txt") // spell-checker:disable-line
        .stdout_contains("\x1b[30;41mcap_pos.txt") // spell-checker:disable-line
        .stdout_does_not_contain("0;41mcap_neg.txt"); // spell-checker:disable-line

    // If ca= is not defined, ensure the specific style (.txt) for the file is used
    let ls_colors = "di=:no=30;41:*.txt=31;41";

    scene
        .ucmd()
        .env("LS_COLORS", ls_colors)
        .arg("--color=always")
        .arg("test/cap_pos.txt")
        .succeeds()
        .stdout_contains("\x1b[31;41mtest/cap_pos.txt"); // spell-checker:disable-line
}

#[cfg(feature = "test_risky_names")]
#[test]
fn test_non_unicode_names() {
    // more extensive unit tests for correct escaping etc. are in the quoting_style module
    let scene = TestScenario::new(util_name!());
    let target_file = uucore::os_str_from_bytes(b"some-dir1/\xC0.file")
        .expect("Only unix platforms can test non-unicode names");
    let target_dir = uucore::os_str_from_bytes(b"some-dir1/\xC0.dir")
        .expect("Only unix platforms can test non-unicode names");
    let at = &scene.fixtures;
    at.mkdir("some-dir1");
    at.touch(target_file);
    at.mkdir(target_dir);

    scene
        .ucmd()
        .arg("--quoting-style=shell-escape")
        .arg("some-dir1")
        .succeeds()
        .stdout_contains("''$'\\300''.dir'")
        .stdout_contains("''$'\\300''.file'");

    scene
        .ucmd()
        .arg("--quoting-style=literal")
        .arg("--show-control-chars")
        .arg("some-dir1")
        .succeeds()
        .stdout_is_bytes(b"\xC0.dir\n\xC0.file\n");
}

#[test]
fn test_time_style_timezone_name() {
    let re_custom_format = Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d* UTC f\n").unwrap();
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    ucmd.env("TZ", "UTC0")
        .args(&["-l", "--time-style=+%Z"])
        .succeeds()
        .stdout_matches(&re_custom_format);
}

#[test]
fn test_unknown_format_specifier() {
    let re_custom_format = Regex::new(r"[a-z-]* \d* [\w.]* [\w.]* \d+ \d{4} %0 \d{9} f\n").unwrap();
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    ucmd.args(&["-l", "--time-style=+%Y %0 %N"])
        .succeeds()
        .stdout_matches(&re_custom_format);
}

#[cfg(all(unix, not(target_vendor = "apple")))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_acl_display_symlink() {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let dir_name = "dir";
    let link_name = "link";
    at.mkdir(dir_name);

    // calling the command directly. xattr requires some dev packages to be installed
    // and it adds a complex dependency just for a test
    match Command::new("setfacl")
        .args(["-d", "-m", "u:bin:rwx", &at.plus_as_string(dir_name)])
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

    at.symlink_dir(dir_name, link_name);

    let re_with_acl = Regex::new(r"[a-z-]*\+\s\d+\s.*link").unwrap();

    scene
        .ucmd()
        .arg("-lLd")
        .arg(link_name)
        .succeeds()
        .stdout_matches(&re_with_acl);

    let test2: uutests::util::CmdResult = scene.ucmd().arg("-l").succeeds();

    let mut iter = test2
        .stdout()
        .split(|b| b == &b'\n')
        .skip(1)
        .filter_map(|line: &[u8]| line.iter().position(|b: &u8| b.is_ascii_digit()));

    let first = iter.next().unwrap();

    assert!(iter.all(|i| i == first));
}

#[cfg(all(unix, not(target_os = "macos")))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_acl_display_symlink_without_dereference() {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let dir_name = "dir";
    let link_name = "link";
    at.mkdir(dir_name);

    match Command::new("setfacl")
        .args(["-d", "-m", "u:bin:rwx", &at.plus_as_string(dir_name)])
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

    at.symlink_dir(dir_name, link_name);

    scene
        .ucmd()
        .arg("-ld")
        .arg(link_name)
        .succeeds()
        .stdout_does_not_contain("+");
}

#[test]
fn ls_emoji_alignment() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("a");
    at.touch("💐");
    at.touch("漢");
    scene
        .ucmd()
        .succeeds()
        .stdout_contains("a")
        .stdout_contains("💐")
        .stdout_contains("漢");
}

// Additional tests for TIME_STYLE and time sorting compatibility with GNU
#[test]
fn test_ls_time_style_env_full_iso() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("t1");

    let out = scene
        .ucmd()
        .env("TZ", "UTC")
        .env("TIME_STYLE", "full-iso")
        .arg("-l")
        .arg("t1")
        .succeeds();

    // Expect an ISO-like timestamp in output (YYYY-MM-DD HH:MM)
    let re = Regex::new(r"\d{4}-\d{2}-\d{2} \d{2}:\d{2}").unwrap();
    assert!(
        re.is_match(out.stdout_str()),
        "unexpected timestamp: {}",
        out.stdout_str()
    );
}

#[test]
fn test_ls_time_style_iso_recent_and_older() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    // Recent file (now)
    at.touch("recent");

    // Recent format for --time-style=iso is %m-%d %H:%M
    let recent = scene
        .ucmd()
        .env("TZ", "UTC")
        .arg("-l")
        .arg("--time-style=iso")
        .arg("recent")
        .succeeds();
    let re_recent = Regex::new(r"(^|\n).*\d{2}-\d{2} \d{2}:\d{2} ").unwrap();
    assert!(
        re_recent.is_match(recent.stdout_str()),
        "recent not matched: {}",
        recent.stdout_str()
    );

    // Older format appends a full ISO date padded (year present)
    let f = at.make_file("older");
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    let older = scene
        .ucmd()
        .arg("-l")
        .arg("--time-style=iso")
        .arg("older")
        .succeeds();
    let re_older = Regex::new(r"(^|\n).*\d{4}-\d{2}-\d{2}  +").unwrap();
    assert!(
        re_older.is_match(older.stdout_str()),
        "older not matched: {}",
        older.stdout_str()
    );
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_ls_time_style_posix_locale_override() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("p1");

    // With LC_ALL=POSIX and TIME_STYLE=posix-full-iso, GNU falls back to locale format like "%b %e %H:%M"
    let out = scene
        .ucmd()
        .env("TZ", "UTC")
        .env("LC_ALL", "POSIX")
        .env("TIME_STYLE", "posix-full-iso")
        .arg("-l")
        .arg("p1")
        .succeeds();
    // Expect month name rather than ISO dashes
    let re_locale = Regex::new(r" [A-Z][a-z]{2} +\d{1,2} +\d{2}:\d{2} ").unwrap();
    assert!(
        re_locale.is_match(out.stdout_str()),
        "locale format not matched: {}",
        out.stdout_str()
    );
}

#[test]
fn test_ls_time_style_precedence_last_wins() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("timefile");

    // time-style first, full-time last -> expect full-iso-like (seconds)
    let out1 = scene
        .ucmd()
        .arg("--time-style=long-iso")
        .arg("--full-time")
        .arg("-l")
        .arg("timefile")
        .succeeds();
    let has_seconds = Regex::new(r"\d{2}:\d{2}:\d{2}")
        .unwrap()
        .is_match(out1.stdout_str());
    assert!(
        has_seconds,
        "expected seconds in full-time: {}",
        out1.stdout_str()
    );

    // full-time first, time-style last -> expect style override (no seconds for long-iso)
    let out2 = scene
        .ucmd()
        .arg("--full-time")
        .arg("--time-style=long-iso")
        .arg("-l")
        .arg("timefile")
        .succeeds();
    let no_seconds = !Regex::new(r"\d{2}:\d{2}:\d{2}")
        .unwrap()
        .is_match(out2.stdout_str());
    assert!(
        no_seconds,
        "expected no seconds in long-iso: {}",
        out2.stdout_str()
    );
}

#[test]
fn test_ls_time_sort_without_long() {
    let scene = TestScenario::new(util_name!());

    // Create two files with deterministic, distinct modification times
    let at = &scene.fixtures;
    let f = at.make_file("a");
    f.set_modified(std::time::UNIX_EPOCH).unwrap();
    at.touch("b");

    // Compare default (name order) vs time-sorted (-t) order; they should differ
    let default_out = scene.ucmd().succeeds();
    let t_out = scene.ucmd().arg("-t").succeeds();

    let def = default_out.stdout_str();
    let t = t_out.stdout_str();
    assert_ne!(def, t);
}

// Tests for -f flag implementation
#[test]
fn test_f_flag_enables_all() {
    // Test that -f enables -a (shows all files including . and ..)
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("visible");
    at.touch(".hidden");

    scene
        .ucmd()
        .arg("-f")
        .succeeds()
        .stdout_contains("visible")
        .stdout_contains(".hidden");
}

#[test]
fn test_f_flag_disables_sorting() {
    // Test that -f disables sorting by verifying it matches -U behavior
    // and that explicitly sorting after -f works (proving sorting was disabled)
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("zebra");
    at.touch("apple");
    at.touch("banana");

    // Get outputs with different flags
    let out_f = scene
        .ucmd()
        .arg("-f")
        .arg("-1")
        .succeeds()
        .stdout_move_str();
    let out_u_all = scene
        .ucmd()
        .arg("-U")
        .arg("-a")
        .arg("-1")
        .succeeds()
        .stdout_move_str();

    // Test that explicit sorting after -f works (proves -f disabled sorting)
    let out_f_then_sort = scene
        .ucmd()
        .arg("-f")
        .arg("--sort=name")
        .arg("-1")
        .succeeds()
        .stdout_move_str();

    // Get sorted output for comparison
    let out_sorted = scene
        .ucmd()
        .arg("-a")
        .arg("-1")
        .succeeds()
        .stdout_move_str();

    // -f output should match -U output (both use directory order)
    assert_eq!(out_f, out_u_all, "-f should match unsorted -U behavior");

    // Explicit --sort after -f should enable sorting
    assert_eq!(
        out_f_then_sort, out_sorted,
        "--sort after -f should enable sorting"
    );
}

#[test]
fn test_f_flag_disables_implicit_color() {
    // Test that -f disables implicit color (not explicitly set)
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.touch("file.txt");

    // -f without explicit --color: should not have color
    let result = scene.ucmd().arg("-f").succeeds().stdout_move_str();
    assert!(
        !result.contains("\x1b["),
        "Color should be disabled with -f alone"
    );
}

#[test]
fn test_explicit_color_always_works_with_f() {
    // Test that explicit --color always enables color, regardless of -f
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.touch("file.txt");

    // --color then -f: explicit --color should still enable color
    let result1 = scene
        .ucmd()
        .arg("--color=always")
        .arg("-f")
        .succeeds()
        .stdout_move_str();
    assert!(
        result1.contains("\x1b["),
        "Explicit --color should work even with -f after"
    );

    // -f then --color: explicit --color should enable color
    let result2 = scene
        .ucmd()
        .arg("-f")
        .arg("--color=always")
        .succeeds()
        .stdout_move_str();
    assert!(
        result2.contains("\x1b["),
        "Explicit --color should work even with -f before"
    );
}

#[test]
fn test_f_overrides_big_a() {
    // Test last-flag-wins between -f and -A using .. as discriminator
    // -f shows .. (all files including . and ..)
    // -A hides .. (almost all, excluding . and ..)
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("visible");
    at.touch(".hidden");

    // -A then -f: -f wins, should show ..
    let out_a_f = scene
        .ucmd()
        .arg("-A")
        .arg("-f")
        .arg("-1")
        .succeeds()
        .stdout_move_str();
    assert!(
        out_a_f.lines().any(|l| l == ".."),
        "-f should win and show .."
    );

    // -f then -A: -A wins, should NOT show ..
    let out_f_a = scene
        .ucmd()
        .arg("-f")
        .arg("-A")
        .arg("-1")
        .succeeds()
        .stdout_move_str();
    assert!(
        !out_f_a.lines().any(|l| l == ".."),
        "-A should win and hide .."
    );
}

#[test]
fn test_f_overrides_sort_flags() {
    // Test last-flag-wins using size-based sorting for determinism
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Both '.' and '..' are sorted by size with -a. Keep the parent
    // private so parallel tests creating temporary directories cannot
    // change its size between the baseline and the -f invocation.
    at.mkdir("files");
    at.write("files/small.txt", "a"); // 1 byte
    at.write("files/medium.txt", "bb"); // 2 bytes
    at.write("files/large.txt", "ccc"); // 3 bytes

    // Get baseline outputs (include -a to match -f behavior which shows all files)
    let out_s = scene
        .ucmd()
        .arg("-S")
        .arg("-a")
        .arg("-1")
        .arg("files")
        .succeeds()
        .stdout_move_str();
    let out_u = scene
        .ucmd()
        .arg("-U")
        .arg("-a")
        .arg("-1")
        .arg("files")
        .succeeds()
        .stdout_move_str();

    // -f then -S: -S wins, should be sorted by size
    let out_f_s = scene
        .ucmd()
        .arg("-f")
        .arg("-S")
        .arg("-1")
        .arg("files")
        .succeeds()
        .stdout_move_str();
    assert_eq!(
        out_f_s, out_s,
        "-S should win: output should be size-sorted"
    );

    // -S then -f: -f wins, should be unsorted
    let out_s_f = scene
        .ucmd()
        .arg("-S")
        .arg("-f")
        .arg("-1")
        .arg("files")
        .succeeds()
        .stdout_move_str();
    assert_eq!(
        out_s_f, out_u,
        "-f should win: output should match unsorted -U"
    );
}

#[test]
fn test_a_overrides_f_files() {
    // Test that -a after -f still shows all files
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("visible");
    at.touch(".hidden");

    scene
        .ucmd()
        .arg("-f")
        .arg("-a")
        .succeeds()
        .stdout_contains(".hidden")
        .stdout_contains("visible");
}

#[test]
fn test_big_u_participates_in_sort_flag_wins() {
    // Test that -U participates in last-flag-wins with sorting flags
    // -U disables sorting (like -f), but can be overridden by other sort flags
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create files with different sizes for predictable sort order
    at.write("small.txt", "a"); // 1 byte
    at.write("medium.txt", "bb"); // 2 bytes
    at.write("large.txt", "ccc"); // 3 bytes

    // Get baseline outputs
    let out_s = scene
        .ucmd()
        .arg("-S")
        .arg("-1")
        .succeeds()
        .stdout_move_str();
    let out_u = scene
        .ucmd()
        .arg("-U")
        .arg("-1")
        .succeeds()
        .stdout_move_str();

    // -U then -S: -S wins, should be sorted by size
    let out_u_s = scene
        .ucmd()
        .arg("-U")
        .arg("-S")
        .arg("-1")
        .succeeds()
        .stdout_move_str();
    assert_eq!(
        out_u_s, out_s,
        "-S should win: output should be size-sorted"
    );

    // -S then -U: -U wins, should match plain -U output
    let out_s_u = scene
        .ucmd()
        .arg("-S")
        .arg("-U")
        .arg("-1")
        .succeeds()
        .stdout_move_str();
    assert_eq!(
        out_s_u, out_u,
        "-U should win: output should match plain -U"
    );

    // Verify size-sorted output is in correct order (this is deterministic)
    let lines: Vec<&str> = out_s.lines().collect();
    assert_eq!(lines[0], "large.txt", "First file should be largest");
    assert_eq!(lines[1], "medium.txt", "Second file should be medium");
    assert_eq!(lines[2], "small.txt", "Third file should be smallest");
}

#[test]
fn test_f_flag_combined_behavior() {
    // Test that -f behaves correctly with all its effects together
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("zebra.txt");
    at.touch(".hidden");
    at.touch("apple.txt");
    at.mkdir("directory");

    let result = scene.ucmd().arg("-f").succeeds().stdout_move_str();

    // Should show hidden files
    assert!(result.contains(".hidden"));
    // Should show all files
    assert!(result.contains("zebra.txt"));
    assert!(result.contains("apple.txt"));
    assert!(result.contains("directory"));
    // Should not contain ANSI color codes
    assert!(!result.contains("\x1b["));
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_f_with_long_format() {
    // Test that -f works with long format (-l)
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file1");
    at.touch(".hidden");

    let result = scene
        .ucmd()
        .arg("-f")
        .arg("-l")
        .succeeds()
        .stdout_move_str();

    // Should show hidden files in long format
    assert!(result.contains(".hidden"));
    assert!(result.contains("file1"));
    // Long format should still work (contains permissions, etc.)
    assert!(result.contains("-rw"));
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_ls_proc_self_fd_no_errors() {
    // Regression test: ReadDir must stay alive until metadata() is called
    // to prevent "cannot access '/proc/self/fd/3'" errors.
    let scene = TestScenario::new(util_name!());

    scene
        .ucmd()
        .arg("-l")
        .arg("/proc/self/fd")
        .succeeds()
        .stderr_does_not_contain("cannot access");
}

#[uutests::wasi_ignore(NoRlimitSetrlimitSupport)]
#[test]
#[cfg(unix)]
fn test_ls_recursive_no_fd_leak() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let deep_path: String = (1..=30)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join("/");
    at.mkdir_all(&deep_path);

    scene
        .ucmd()
        .arg("-R")
        .arg("1")
        .limit(Resource::NOFILE, 20, 20)
        .succeeds()
        .no_stderr();
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_ls_non_utf8_hidden() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch(OsStr::from_bytes(b".hidden\x80"));

    scene.ucmd().succeeds().stdout_does_not_contain(".hidden");
}

#[test]
fn test_ls_a_dotdot_no_error_on_wasi() {
    // On WASI the sandbox may block access to ".." at the preopened root.
    // ls -a should still succeed and show ".." without an error message.
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("-a")
        .arg("-1")
        .succeeds()
        .stdout_contains("..")
        .no_stderr();
}

#[test]
fn test_ls_al_no_capabilities_insufficient_on_wasi() {
    // `ls -al` reads metadata for every entry including "..". Without the
    // WASI fallback, stat on ".." at the preopened root returns
    // ERRNO_NOTCAPABLE, which surfaces to the user as "Capabilities
    // insufficient". Guard against that regression here.
    let scene = TestScenario::new(util_name!());
    let out = scene.ucmd().arg("-al").succeeds();
    out.no_stderr();
    assert!(
        !out.stdout_str().contains("Capabilities insufficient"),
        "ls -al stdout leaked a WASI capability error: {}",
        out.stdout_str()
    );
}

// https://github.com/uutils/coreutils/issues/13280
// options `--sort`, `--format`, `--time`, and `--blocksize` may be detached
#[test]
fn test_long_options_detached() {
    new_ucmd!().arg("--sort").arg("name").succeeds();
    new_ucmd!().arg("--format").arg("single-column").succeeds();
    new_ucmd!().arg("--time").arg("mtime").succeeds();
    new_ucmd!().arg("--block-size").arg("512").succeeds();
}

// Without -R a directory can never be revisited, so ls should not spend a stat
// recording it for the loop detection that only recursion consults.
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
fn test_no_extra_stat_without_recursion() {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    scene.fixtures.mkdir("some-dir");

    let stats_of_some_dir = |args: &[&str]| -> Option<usize> {
        let output = Command::new("strace")
            .args(["-qq", "-e", "trace=stat,statx,lstat,newfstatat"])
            .arg(&scene.bin_path)
            .arg(scene.util_name.as_str())
            .args(args)
            .current_dir(scene.fixtures.as_string())
            .output()
            .ok()?;
        let trace = String::from_utf8_lossy(&output.stderr);
        // No syscalls traced at all means strace could not do its job here.
        if !trace.contains('(') {
            return None;
        }
        Some(trace.lines().filter(|l| l.contains("\"some-dir\"")).count())
    };

    let Some(count) = stats_of_some_dir(&["-F", "--color=always", "some-dir"]) else {
        return; // strace unavailable, e.g. restricted ptrace in a container
    };
    assert_eq!(count, 1, "expected a single stat of the directory operand");
}

#[cfg(target_os = "linux")]
#[test]
fn test_write_error() {
    let ts = TestScenario::new(util_name!());

    ts.fixtures.touch("dummy_file.txt");

    let dev_full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();

    ts.ucmd()
        .set_stdout(dev_full)
        .fails_with_code(2)
        .stderr_is("ls: write error: No space left on device\n");
}

#[cfg(target_os = "linux")]
#[test]
fn test_dired_write_error() {
    let ts = TestScenario::new(util_name!());

    let dev_full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();

    // Nothing is buffered for a failing operand, so the trailer is the first
    // thing written: it must report the error rather than panic.
    ts.ucmd()
        .args(&["--dired", "nonexistent"])
        .set_stdout(dev_full)
        .fails_with_code(2)
        .stderr_is(concat!(
            "ls: cannot access 'nonexistent': No such file or directory\n",
            "ls: write error: No space left on device\n",
        ));
}

#[cfg(unix)]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_ls_long_stat_failure_is_reported() {
    use rustix::process::geteuid;
    use std::os::unix::fs::PermissionsExt;

    // root bypasses the directory search permission check this relies on
    if geteuid().is_root() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("dir/file");
    at.symlink_file("/", "dir/link");
    // readable but not searchable: read_dir() succeeds while stat() on the
    // entries fails with EACCES
    at.set_mode("dir", 0o600);

    ucmd.args(&["-l", "dir"])
        .fails_with_code(1)
        .stdout_contains("? file")
        .stdout_contains("? link")
        .stderr_contains("cannot access 'dir/file': Permission denied")
        .stderr_contains("cannot access 'dir/link': Permission denied");

    // restore so that the test directory can be cleaned up
    std::fs::set_permissions(at.plus("dir"), std::fs::Permissions::from_mode(0o700)).unwrap();
}

#[cfg(unix)]
#[test]
fn test_ls_recursive_reports_unreadable_dir_in_order() {
    use rustix::process::geteuid;
    use std::os::unix::fs::PermissionsExt;

    // root can open the directory anyway
    if geteuid().is_root() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("d/a/a1");
    at.mkdir("d/b");
    at.mkdir_all("d/c/c1");
    at.set_mode("d/b", 0o000);

    ucmd.args(&["-R", "d"])
        .stderr_to_stdout()
        .fails_with_code(1)
        .stdout_is(
            "d:\na\nb\nc\n\nd/a:\na1\n\nd/a/a1:\n\
             ls: cannot open directory 'd/b': Permission denied\n\
             \nd/c:\nc1\n\nd/c/c1:\n",
        );

    // restore so that the test directory can be cleaned up
    std::fs::set_permissions(at.plus("d/b"), std::fs::Permissions::from_mode(0o700)).unwrap();
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_unknown_unit_of_block_size() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .arg("--block-size=1fb")
            .fails_with_code(2);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
ls: invalid --block-size argument '1fb'
   ╭─[ ls:1:18 ]
   │
 1 │ ls --block-size=1fb
   │                  ─┬
   │                   ╰── not a known unit
   │
   │ Help: a size is a number and an optional unit: K, M, G and so on for 1024, KB, MB, GB for 1000
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_a_zero_block_size() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--block-size", "0"])
            .fails_with_code(2);
        let stderr = result.stderr_as_displayed();

        assert_eq!(result.caret_column(), Some(17));
        assert!(!stderr.contains("not a known unit"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .arg("--block-size=1fb")
            .fails_with_code(2)
            .stderr_is("ls: invalid --block-size argument '1fb'\n");
    }
}

#[test]
fn test_time_style_unambiguous_prefixes() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("test");
    for style in ["full-iso", "long-iso", "iso", "locale"] {
        let expected = scene
            .ucmd()
            .args(&["-l", "--time-style", style, "test"])
            .succeeds()
            .stdout_str()
            .to_owned();
        let min_len = if style.starts_with("lo") { 3 } else { 1 };
        for len in min_len..=style.len() {
            for prefix in ["", "posix-"] {
                let value = format!("{prefix}{}", &style[..len]);
                scene
                    .ucmd()
                    .args(&["-l", "--time-style", &value, "test"])
                    .succeeds()
                    .stdout_is(&expected);
                scene
                    .ucmd()
                    .env("TIME_STYLE", &value)
                    .args(&["-l", "test"])
                    .succeeds()
                    .stdout_is(&expected);
            }
        }
    }
}

#[test]
fn test_time_style_ambiguous_and_invalid_prefixes() {
    for value in [
        "l",
        "lo",
        "posix-l",
        "posix-lo",
        "posix-",
        "full-isox",
        "Locale",
    ] {
        new_ucmd!()
            .env("LC_ALL", "en_US.UTF-8")
            .args(&["-l", "--time-style", value])
            .fails()
            .code_is(2)
            .stderr_contains("invalid --time-style argument");
        new_ucmd!()
            .env("LC_ALL", "en_US.UTF-8")
            .env("TIME_STYLE", value)
            .arg("-l")
            .fails()
            .code_is(2)
            .stderr_contains("invalid --time-style argument");
    }
}

#[test]
fn test_ls_dereference_looped_symlinks_recursive_nested() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("loop");
    at.mkdir("loop/a");
    at.relative_symlink_dir("..", "loop/a/back");

    ucmd.args(&["-RL", "loop"])
        .fails_with_code(2)
        .stderr_contains("not listing already-listed directory");
}

#[test]
fn test_ls_dereference_cross_branch_alias_after_first_branch_completes() {
    let (at, mut ucmd) = at_and_ucmd!();

    let top_a_target = &path!("top", "a", "target");
    let top_b = &path!("top", "b");

    at.mkdir_all(top_a_target);
    at.touch(top_a_target.join("file"));
    at.mkdir_all(top_b);
    at.relative_symlink_dir(path!("..", "a", "target"), top_b.join("link"));

    let result = ucmd.args(&["-RL", "top"]).succeeds();
    result
        .stdout_contains("target:\nfile")
        .stdout_contains("link:\nfile")
        .no_stderr();
}

#[test]
fn test_ls_dereference_sibling_alias_not_already_listed() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("top");
    at.mkdir("top/real");
    at.touch("top/real/file");
    at.relative_symlink_dir("real", "top/link");

    let result = ucmd.args(&["-RL", "top"]).succeeds();
    result
        .stdout_contains("real:\nfile")
        .stdout_contains("link:\nfile")
        .no_stderr();
}

#[rstest::rstest]
#[case(&["-lL", "."], "entry")]
#[case(&["-lLZ", "."], "entry")]
#[case(&["-lLd", "entry"], "entry")]
#[case(&["--dereference-command-line-symlink-to-dir", "-d", "--color=always", "entry"], "entry")]
#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
fn test_dereferenced_metadata_is_cached(#[case] args: &[&str], #[case] path: &str) {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    scene.fixtures.mkdir("target");
    scene.fixtures.symlink_dir("target", "entry");

    let Ok(output) = Command::new("strace")
        .args(["-qq", "-e", "trace=stat,statx,lstat,newfstatat"])
        .arg(&scene.bin_path)
        .arg(scene.util_name.as_str())
        .args(args)
        .current_dir(scene.fixtures.as_string())
        .output()
    else {
        return;
    };
    let trace = String::from_utf8_lossy(&output.stderr);
    if !trace.contains('(') {
        return; // strace unavailable, e.g. restricted ptrace in a container
    }
    assert!(output.status.success(), "{trace}");
    let count = trace
        .lines()
        .filter(|line| line.contains(&format!("\"{path}\"")))
        .count();
    assert_eq!(count, 1, "expected one metadata lookup of {path}: {trace}");
}

#[cfg(unix)]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[rstest::rstest]
fn test_dereferenced_context_reports_error_once(
    #[values("-LZ", "-lL", "-lLZ")] flag: &str,
    #[values(false, true)] command_line: bool,
) {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.mkdir("dir");
    scene.fixtures.symlink_file("missing", "dir/broken");

    let operand = if command_line { "dir/broken" } else { "dir" };
    scene
        .ucmd()
        .args(&[flag, operand])
        .fails_with_code(if command_line { 2 } else { 1 })
        .stderr_is("ls: cannot access 'dir/broken': No such file or directory\n");
}

#[cfg(feature = "json")]
#[test]
// Windows file names cannot hold a tab or a double quote.
#[cfg(not(windows))]
fn test_ls_json_names() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("tab\there \"quoted\"");
    at.touch("plain");
    ucmd.args(&["--output-format=json", "-m"])
        .succeeds()
        .stdout_only("[{\"filename\":\"plain\"},{\"filename\":\"tab\\there \\\"quoted\\\"\"}]\n");
}

#[cfg(feature = "json")]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_ls_json_long() {
    use filetime::{FileTime, set_file_mtime};
    use std::os::unix::fs::MetadataExt;

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("setuid", "seven b");
    at.set_mode("setuid", 0o4750);
    set_file_mtime(
        at.plus("setuid"),
        FileTime::from_unix_time(1_234_567_890, 0),
    )
    .unwrap();
    let result = ucmd
        .env("TZ", "UTC0")
        .args(&["--output-format=json", "-n", "--time-style=long-iso"])
        .succeeds();
    let entries: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    let metadata = at.metadata("setuid");
    assert_eq!(
        entries,
        serde_json::json!([{
            "filename": "setuid",
            "flags": "-rwsr-x---",
            "links": 1,
            "owner": metadata.uid().to_string(),
            "group": metadata.gid().to_string(),
            "size": 7,
            "date": "2009-02-13 23:31",
            "epoch": 1_234_567_890
        }])
    );
}

#[cfg(feature = "json")]
#[test]
fn test_ls_json_recursive_parent() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("outer/inner");
    at.touch("outer/inner/leaf");
    // The JSON escapes the backslash of a Windows path.
    let sep = if cfg!(windows) { r"\\" } else { "/" };
    ucmd.args(&["--output-format=json", "-R", "outer"])
        .succeeds()
        .stdout_only(format!(
            "[{{\"filename\":\"inner\",\"parent\":\"outer\"}},\
             {{\"filename\":\"leaf\",\"parent\":\"outer{sep}inner\"}}]\n"
        ));
}

#[cfg(feature = "json")]
#[test]
#[cfg(unix)]
fn test_ls_json_long_change_time_sorts_by_name() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("first");
    scene.fixtures.touch("second");
    // `second` has the newest ctime; -l keeps sorting by name anyway.
    scene.fixtures.set_mode("second", 0o600);
    let args = ["-lc", "first", "second"];
    let text = scene.ucmd().args(&args).succeeds().stdout_move_str();
    let text_names: Vec<&str> = text
        .lines()
        .map(|line| line.rsplit(' ').next().unwrap())
        .collect();
    let result = scene
        .ucmd()
        .arg("--output-format=json")
        .args(&args)
        .succeeds();
    let entries: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    let json_names: Vec<&str> = entries
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["filename"].as_str().unwrap())
        .collect();
    assert_eq!(json_names, text_names);
    assert_eq!(json_names, ["first", "second"]);
}

#[cfg(feature = "json")]
#[rstest::rstest]
#[case::keeps_long(&["-l", "--output-format=text"], "-l")]
#[case::cancels_json(&["--output-format=json", "--output-format=text"], "-1")]
fn test_ls_output_format_text(#[case] args: &[&str], #[case] plain: &str) {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("lone");
    let expected = scene.ucmd().arg(plain).succeeds().stdout_move_str();
    scene.ucmd().args(args).succeeds().stdout_only(expected);
}

#[test]
fn test_parser_posix_ordering_after_required_value() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("first");
    scene.fixtures.touch("--reverse");
    scene.fixtures.touch("--help");
    scene.fixtures.touch("--");
    let prefix = ["--width", "80", "-d1", "first"];
    scene
        .ucmd()
        .args(&prefix)
        .arg("--reverse")
        .succeeds()
        .stdout_only("first\n");
    for value in ["1", ""] {
        scene
            .ucmd()
            .env("POSIXLY_CORRECT", value)
            .args(&prefix)
            .arg("--reverse")
            .succeeds()
            .stdout_only("--reverse\nfirst\n");
        scene
            .ucmd()
            .env("POSIXLY_CORRECT", value)
            .args(&prefix)
            .arg("--help")
            .succeeds()
            .stdout_only("--help\nfirst\n");
        scene
            .ucmd()
            .env("POSIXLY_CORRECT", value)
            .args(&["-d1", "first", "--", "--help"])
            .succeeds()
            .stdout_only("--\n--help\nfirst\n");
    }
    scene
        .ucmd()
        .args(&["-d1", "--", "first", "--reverse"])
        .succeeds()
        .stdout_only("--reverse\nfirst\n");
}

#[test]
fn test_parser_optional_values_leave_following_operand() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("never");
    scene.fixtures.touch("auto");
    // These optional values are only recognized with '=', so the following
    // word is a filename even when it is also a valid value.
    for option in ["--color", "--hyperlink", "--classify"] {
        for operand in ["never", "auto"] {
            scene
                .ucmd()
                .args(&[option, operand])
                .succeeds()
                .stdout_contains(operand);
        }
    }
    scene.fixtures.mkdir("dir");
    scene
        .ucmd()
        .args(&["-Fd", "dir"])
        .succeeds()
        .stdout_only("dir/\n");
    // Preserve the existing uutils short-form extension while allowing -Fl
    // to be scanned as two flags.
    scene
        .ucmd()
        .args(&["-F=never", "-d", "dir"])
        .succeeds()
        .stdout_only("dir\n");
    scene
        .ucmd()
        .args(&["-Fdl", "dir"])
        .succeeds()
        .stdout_contains(" dir/\n");
}

#[test]
fn test_parser_help_and_version_terminate_in_order() {
    for display in ["--help", "--version"] {
        for (invalid, code) in [
            ("--format=invalid", 1),
            ("--color=invalid", 1),
            ("--sort=invalid", 1),
            ("--time=invalid", 1),
            ("--block-size=invalid", 2),
            ("--width=invalid", 2),
            ("--tabsize=invalid", 2),
        ] {
            new_ucmd!()
                .args(&[invalid, display])
                .fails_with_code(code)
                .no_stdout();
            new_ucmd!().args(&[display, invalid]).succeeds().no_stderr();
        }
        new_ucmd!()
            .args(&["--time-style=invalid", display])
            .succeeds()
            .no_stderr();
    }
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("file");
    // A required option value can begin with '-', including a literal '--'.
    scene
        .ucmd()
        .args(&["--ignore", "--help", "file"])
        .succeeds()
        .stdout_only("file\n");
    scene
        .ucmd()
        .args(&["--ignore", "--", "--help"])
        .succeeds()
        .stdout_contains("Usage:");
    scene
        .ucmd()
        .args(&["--format", "--", "--help"])
        .fails_with_code(1)
        .no_stdout();
}

#[test]
fn test_parser_required_patterns_consume_option_looking_values() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("a");
    scene.fixtures.touch("b");
    for option in ["--ignore", "--hide", "-I"] {
        for value in ["--help", "--version", "--"] {
            // A consumed '--' must not terminate scanning: -r still reverses
            // the listing. Consumed display flags must not produce help.
            scene
                .ucmd()
                .args(&["-1", option, value, "-r", "a", "b"])
                .succeeds()
                .stdout_only("b\na\n");
        }
    }
    for attached in ["-I--help", "-I--version", "-I--"] {
        scene
            .ucmd()
            .args(&["-1", attached, "-r", "a", "b"])
            .succeeds()
            .stdout_only("b\na\n");
    }
}

#[test]
fn test_successful_listing_does_not_construct_help() {
    use ls::ProgramMode;
    use std::ffi::OsString;

    fn unexpected_presentation() -> clap::Command {
        panic!("a successful runtime parse constructed presentation metadata");
    }
    let scene = TestScenario::new(util_name!());
    scene.fixtures.mkdir("empty");
    for mode in [ProgramMode::Ls, ProgramMode::Dir, ProgramMode::Vdir] {
        let arguments = vec![
            OsString::from("ls"),
            OsString::from("--format=single-column"),
            OsString::from("--color=never"),
            scene.fixtures.plus("empty").into_os_string(),
        ];
        ls::run(arguments.into_iter(), mode, unexpected_presentation).unwrap();
    }
}

#[test]
fn test_parser_format_interactions_within_clusters() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("a");
    scene.fixtures.touch("b");
    for cluster in ["-lC1", "-gC1", "-oC1", "-nC1", "-ClC1"] {
        scene.ucmd().arg(cluster).succeeds().stdout_only("a\nb\n");
    }
    for cluster in ["-l1C", "-g1C", "-o1C", "-n1C"] {
        scene
            .ucmd()
            .args(&[cluster, "--tabsize=0", "--width=80"])
            .succeeds()
            .stdout_only("a  b\n");
    }
    for cluster in ["-l1", "-1l1", "-g1", "-o1", "-n1"] {
        scene
            .ucmd()
            .arg(cluster)
            .succeeds()
            .stdout_contains("total ")
            .stdout_contains(" a\n");
    }
}

#[test]
fn test_parser_repeated_size_formats_validate_each_value() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write_bytes("file", &[0; 2048]);
    for options in [
        vec!["--block-size=512", "-h", "--si", "--block-size=1024"],
        vec!["-h", "--block-size=512", "--si", "--block-size=1024", "-k"],
    ] {
        scene
            .ucmd()
            .arg("-l")
            .args(&options)
            .arg("file")
            .succeeds()
            .stdout_contains(" 2 ");
    }
    scene
        .ucmd()
        .args(&["-l", "--block-size=512", "--si", "-h", "file"])
        .succeeds()
        .stdout_contains("2.0K");
    scene
        .ucmd()
        .args(&["--block-size=invalid", "--block-size=1"])
        .fails_with_code(2)
        .no_stdout();
}

#[test]
fn test_parser_time_sort_depends_on_final_format_and_explicit_sort() {
    use filetime::{FileTime, set_file_times};
    let scene = TestScenario::new(util_name!());
    for (name, access) in [("a", 1_600_000_000), ("b", 1_700_000_000)] {
        scene.fixtures.touch(name);
        set_file_times(
            scene.fixtures.plus(name),
            FileTime::from_unix_time(access, 0),
            FileTime::from_unix_time(1_600_000_000, 0),
        )
        .unwrap();
    }
    scene.ucmd().arg("-u").succeeds().stdout_only("b\na\n");
    scene
        .ucmd()
        .args(&["-u", "--sort=name"])
        .succeeds()
        .stdout_only("a\nb\n");
    for options in [["-lu", "--sort=time"], ["-u", "-lt"]] {
        let result = scene.ucmd().args(&options).succeeds();
        let names: Vec<_> = result
            .stdout_str()
            .lines()
            .skip(1)
            .map(|line| line.split_whitespace().last().unwrap())
            .collect();
        assert_eq!(names, ["b", "a"]);
    }
    for options in [["-ul", "--sort=name"], ["-u", "-l"]] {
        let result = scene.ucmd().args(&options).succeeds();
        let names: Vec<_> = result
            .stdout_str()
            .lines()
            .skip(1)
            .map(|line| line.split_whitespace().last().unwrap())
            .collect();
        assert_eq!(names, ["a", "b"]);
    }
    // Both time selectors use the same ordering rule; -u after -c restores
    // access time instead of making the two flags independently sticky.
    scene.ucmd().arg("-cu").succeeds().stdout_only("b\na\n");
}

#[cfg(all(unix, not(target_vendor = "apple")))] // Apple filesystems require UTF-8 names.
#[test]
#[cfg_attr(wasi_runner, ignore = "WASI argument strings must be valid UTF-8")]
fn test_parser_posix_non_utf8_operands() {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::ffi::OsStringExt;
    let scene = TestScenario::new(util_name!());
    let raw = OsString::from_vec(b"raw_\xff".to_vec());
    std::fs::write(scene.fixtures.plus(&raw), b"").unwrap();
    scene.fixtures.touch("--reverse");
    for value in ["1", ""] {
        scene
            .ucmd()
            .env("POSIXLY_CORRECT", value)
            .args(&[
                OsStr::new("--width"),
                OsStr::new("80"),
                OsStr::new("-d1"),
                &raw,
                OsStr::new("--reverse"),
            ])
            .succeeds()
            .stdout_only_bytes(b"--reverse\nraw_\xff\n");
    }
    scene
        .ucmd()
        .args(&[OsStr::new("-d1"), OsStr::new("--"), raw.as_os_str()])
        .succeeds()
        .stdout_only_bytes(b"raw_\xff\n");
}

#[test]
fn test_short_version_is_preserved() {
    new_ucmd!()
        .arg("-V")
        .succeeds()
        .stdout_only(format!("ls {}\n", uucore::crate_version!()));
}

#[test]
fn test_parser_existing_short_value_equals_extension() {
    let scene = TestScenario::new(util_name!());
    for name in ["a", "=a", "plain"] {
        scene.fixtures.touch(name);
    }
    scene
        .ucmd()
        .args(&["-w=80", "-T=4", "-I=a"])
        .succeeds()
        .stdout_only("=a\nplain\n");
    scene
        .ucmd()
        .arg("-I==a")
        .succeeds()
        .stdout_only("a\nplain\n");
    // A separate value keeps its leading '=', so both spellings can express
    // the literal ignore pattern '=a'.
    scene
        .ucmd()
        .args(&["-I", "=a"])
        .succeeds()
        .stdout_only("a\nplain\n");
}

#[cfg(unix)]
#[test]
#[cfg_attr(wasi_runner, ignore = "WASI argument strings must be valid UTF-8")]
fn test_parser_rejects_unsupported_non_utf8_patterns_in_order() {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::ffi::OsStringExt;
    let pattern = OsString::from_vec(b"raw_\xff".to_vec());
    for option in ["--ignore", "--hide", "-I"] {
        new_ucmd!()
            .args(&[OsStr::new(option), &pattern])
            .fails_with_code(2)
            .no_stdout();
        new_ucmd!()
            .args(&[OsStr::new(option), &pattern, OsStr::new("--help")])
            .fails_with_code(2)
            .no_stdout();
        new_ucmd!()
            .args(&[OsStr::new("--help"), OsStr::new(option), &pattern])
            .succeeds()
            .no_stderr();
    }
}

#[test]
fn test_plain_choice_aliases_and_message_locale() {
    let expected = "ls: ambiguous argument 'a' for '--color'\nValid arguments are:\n  - 'always', 'yes', 'force'\n  - 'never', 'no', 'none'\n  - 'auto', 'tty', 'if-tty'\nTry 'ls --help' for more information.\n";
    for locale in ["C", "POSIX"] {
        new_ucmd!()
            .env("LC_ALL", locale)
            .env("LC_MESSAGES", "en_US.UTF-8")
            .arg("--col=a")
            .fails_with_code(1)
            .no_stdout()
            .stderr_is(expected);
    }
    new_ucmd!()
        .env("LC_ALL", "")
        .env("LC_MESSAGES", "en_US.UTF-8")
        .env("LANG", "C")
        .arg("--color=a")
        .fails_with_code(1)
        .stderr_contains("invalid value 'a'");
}

#[test]
fn test_plain_time_style_errors() {
    let choices = concat!(
        "Valid arguments are:\n",
        "  - [posix-]full-iso\n",
        "  - [posix-]long-iso\n",
        "  - [posix-]iso\n",
        "  - [posix-]locale\n",
        "  - +FORMAT (e.g., +%H:%M) for a 'date'-style format\n",
        "Try 'ls --help' for more information.\n",
    );
    for (value, kind) in [("", "ambiguous"), ("lo", "ambiguous"), ("xyz", "invalid")] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .args(&["-l", "--time-style", value])
            .fails_with_code(2)
            .no_stdout()
            .stderr_is(format!(
                "ls: {kind} argument '{value}' for 'time style'\n{choices}"
            ));
    }
}

#[test]
fn test_grid_skips_a_single_column_tab() {
    let scene = TestScenario::new(util_name!());
    for name in ["abc", "def"] {
        scene.fixtures.touch(name);
    }
    for direction in ["-C", "-x"] {
        for (tabs, expected) in [("-T4", "abc  def\n"), ("-T1", "abc\t def\n")] {
            scene
                .ucmd()
                .args(&[direction, "-w20", tabs])
                .succeeds()
                .stdout_only(expected);
        }
    }
}

#[test]
fn test_literal_names_and_rendered_names_keep_their_separators() {
    let scene = TestScenario::new(util_name!());
    for name in ["a,b", "two words"] {
        scene.fixtures.touch(name);
    }
    for (args, expected) in [
        (vec!["--zero"], "a,b\0two words\0"),
        (vec!["-1N"], "a,b\ntwo words\n"),
        (vec!["-1Q"], "\"a,b\"\n\"two words\"\n"),
        (vec!["-CN", "-w0"], "a,b  two words\n"),
        (vec!["-mb", "-w0"], "a\\,b, two\\ words\n"),
    ] {
        scene
            .ucmd()
            .args(&args)
            .succeeds()
            .stdout_only_bytes(expected.as_bytes());
    }
}

#[cfg(unix)]
#[test]
fn test_comma_wrapping_reserves_only_nonfinal_separators() {
    let scene = TestScenario::new(util_name!());
    for name in ["a\nb", "c,d", "end"] {
        scene.fixtures.touch(name);
    }
    // Width 8 fits the final pair without a trailing comma, but the
    // first pair needs a ninth column for its comma.
    for (args, expected) in [
        (vec!["-mN", "-w8"], "a?b,\nc,d, end\n"),
        (vec!["-mN", "-w9"], "a?b, c,d,\nend\n"),
        (vec!["-mN", "-w0"], "a\nb, c,d, end\n"),
        (vec!["--zero", "-mN", "-w9"], "a\nb, c,d,\0end\0"),
    ] {
        scene
            .ucmd()
            .env("LC_ALL", "C")
            .args(&args)
            .succeeds()
            .stdout_only_bytes(expected.as_bytes());
    }
}

#[test]
fn test_zero_terminates_every_wrapped_row() {
    let scene = TestScenario::new(util_name!());
    for name in ["abc", "def"] {
        scene.fixtures.touch(name);
    }
    for (format, width, expected) in [
        ("-x", "-w4", "abc\0def\0"),
        ("-C", "-w4", "abc\0def\0"),
        ("-C", "-w0", "abc  def\0"),
        ("-m", "-w4", "abc,\0def\0"),
    ] {
        scene
            .ucmd()
            .args(&["--zero", format, width])
            .succeeds()
            .stdout_only_bytes(expected.as_bytes());
    }
}

#[test]
#[cfg(unix)]
fn test_group_directories_first_marks_only_directory_link_targets() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("target");
    at.touch("file");
    std::os::unix::fs::symlink("target", at.plus("link")).unwrap();
    std::os::unix::fs::symlink("file", at.plus("regular")).unwrap();
    std::os::unix::fs::symlink("missing", at.plus("broken")).unwrap();
    // Group by target type, preserving reverse order within each group.
    scene
        .ucmd()
        .env("LC_ALL", "C")
        .args(&["-1r", "--group-directories-first"])
        .succeeds()
        .stdout_only("target\nlink\nregular\nfile\nbroken\n");
    scene
        .ucmd()
        .args(&["-lp", "--group-directories-first"])
        .succeeds()
        .stdout_contains("link -> target/\n")
        .stdout_contains("regular -> file\n")
        .stdout_contains("broken -> missing\n")
        .no_stderr();
    scene
        .ucmd()
        .arg("-lp")
        .succeeds()
        .stdout_contains("link -> target\n");
}

#[test]
#[cfg(unix)]
fn test_tab_size_overflow_distinguishes_invalid_suffix() {
    let overflow = "18446744073709551616";
    // The host test is Unix even when the guest lacks the Unix errno suffix.
    let suffix = if cfg!(wasi_runner) {
        String::new()
    } else {
        let error = std::io::Error::from_raw_os_error(libc::EOVERFLOW);
        format!(": {}", uucore::error::strip_errno(&error))
    };
    new_ucmd!()
        .env("LC_ALL", "C")
        .args(&["-T", overflow])
        .fails_with_code(2)
        .stderr_is(format!("ls: invalid tab size: '{overflow}'{suffix}\n"));
    new_ucmd!()
        .env("LC_ALL", "C")
        .arg(format!("--tabsize={overflow}x"))
        .fails_with_code(2)
        .stderr_is(format!("ls: invalid tab size: '{overflow}x'\n"));
}

#[test]
fn test_empty_long_name_lists_canonical_options_in_diagnostic_order() {
    for argument in ["--=", "--=value"] {
        new_ucmd!()
            .arg(argument)
            .fails_with_code(2)
            .no_stdout()
            .stderr_contains(format!(
                "option '{argument}' is ambiguous; possibilities: '--all' '--escape' '--directory' '--dired'"
            ))
            .stderr_contains("'--context' '--author' '--help' '--version'\n")
            .stderr_does_not_contain("'--long'")
            .stderr_does_not_contain("'--l'")
            .stderr_does_not_contain("'--output-format'");
    }
    new_ucmd!()
        .arg("--d")
        .fails_with_code(2)
        .stderr_contains(concat!(
            "'--directory' '--dired' '--dereference-command-line' ",
            "'--dereference-command-line-symlink-to-dir' '--dereference'"
        ));
}

#[test]
fn test_format_suggests_canonical_vertical_and_explains_ambiguous_alias() {
    new_ucmd!()
        .arg("--format=ha")
        .fails_with_code(1)
        .stderr_contains("  - 'vertical'\n  - 'single-column'")
        .stderr_does_not_contain("'columns'");
    new_ucmd!()
        .arg("--format=co")
        .fails_with_code(1)
        .stderr_contains("ambiguous argument")
        .stderr_contains("'vertical', 'columns'");
}

#[test]
fn test_width_beyond_signed_range_uses_unlimited_layout() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("aaaaaa");
    scene.fixtures.touch("bb");
    for (width, expected) in [
        ("65536", "aaaaaa\tbb\n"),
        ("18446744073709551616", "aaaaaa  bb\n"),
    ] {
        scene
            .ucmd()
            .args(&["-C", "-T8", "-w", width])
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_explicit_color_rules_override_dumb_terminal() {
    let (at, mut command) = at_and_ucmd!();
    at.mkdir("directory");
    command
        .env("TERM", "dumb")
        .env("LS_COLORS", "di=01;34")
        .args(&["--color=always", "-1"])
        .succeeds()
        .stdout_contains("\x1b[01;34mdirectory\x1b[0m");
}

#[cfg(all(unix, not(target_vendor = "apple")))]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_sort_width_measures_rendered_name() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch(OsStr::from_bytes(b"z\xff"));
    scene.fixtures.touch("aa");
    for (style, expected) in [
        ("-N", b"z\xff\naa\n".as_slice()),
        ("-Q", b"\"aa\"\n\"z\\377\"\n"),
    ] {
        scene
            .ucmd()
            .env("LC_ALL", "C")
            .args(&["--sort=width", style])
            .succeeds()
            .stdout_only_bytes(expected);
    }
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_unsorted_dot_positions_match_directory_stream() {
    use rustix::fs::{Dir, Mode, OFlags, open};
    let scene = TestScenario::new(util_name!());
    for name in ["alpha", "beta", "z10", "with space", ".hidden", "child"] {
        scene.fixtures.touch(name);
    }
    let fd = open(
        scene.fixtures.plus("."),
        OFlags::RDONLY | OFlags::DIRECTORY,
        Mode::empty(),
    )
    .unwrap();
    let mut names = Vec::new();
    for entry in Dir::new(fd).unwrap() {
        names.push(entry.unwrap().file_name().to_str().unwrap().to_owned());
    }
    let expected = format!("{}\n", names.join("\n"));
    for args in [&["-1f"][..], &["-1aU", "-r"]] {
        scene.ucmd().args(args).succeeds().stdout_only(&expected);
    }
    names.retain(|name| name != "alpha" && name != ".");
    scene
        .ucmd()
        .args(&["-1f", "-Ialpha", "-I."])
        .succeeds()
        .stdout_only(format!("{}\n", names.join("\n")));
}

#[cfg(unix)]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_dot_in_symlink_directory_is_a_directory() {
    let (at, mut command) = at_and_ucmd!();
    at.mkdir("target");
    at.symlink_dir("target", "link");
    let result = command.args(&["-1fp", "link"]).succeeds();
    let mut names: Vec<_> = result.stdout_str().lines().collect();
    names.sort_unstable();
    assert_eq!(names, ["../", "./"]);
}

#[test]
fn test_vertical_grid_resets_first_color_in_output_order() {
    let (at, mut command) = at_and_ucmd!();
    at.touch("a");
    at.mkdir("b");
    at.mkdir("c");
    at.touch("d");
    command
        .env("TERM", "dumb")
        .env("LS_COLORS", "di=01;34")
        .args(&["--color=always", "-C", "-w6"])
        .succeeds()
        .stdout_only("a  \x1b[0m\x1b[01;34mc\x1b[0m\n\x1b[01;34mb\x1b[0m  d\n");
}

#[test]
fn test_grid_quote_padding_precedes_color_reset() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("a space");
    scene.fixtures.touch("z.tint");
    for direction in ["-C", "-x"] {
        for (width, separator) in [("-w40", "  "), ("-w15", "\n")] {
            scene
                .ucmd()
                .env("LC_ALL", "C")
                .env("TERM", "xterm")
                .env("LS_COLORS", "*.tint=35")
                .args(&[
                    direction,
                    width,
                    "-T0",
                    "--color=always",
                    "--quoting-style=shell",
                ])
                .succeeds()
                .stdout_only(format!(
                    "'a space'{separator} \x1b[0m\x1b[35mz.tint\x1b[0m\n"
                ));
        }
    }
}

#[test]
fn test_block_size_env_formats_lengths_and_allocations_independently() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write_bytes("file", &[0; 2048]);
    for (var, value, flags, length) in [
        ("BLOCK_SIZE", "human-readable", "-ls", "2.0K"),
        ("LS_BLOCK_SIZE", "si", "-ls", "2.1k"),
        ("BLOCKSIZE", "human-readable", "-ls", "2048"),
        ("BLOCK_SIZE", "human-readable", "-lsk", "2.0K"),
        ("BLOCK_SIZE", "si", "-lsh", "2.0K"),
    ] {
        let result = scene
            .ucmd()
            .env(var, value)
            .args(&[flags, "file"])
            .succeeds();
        result.stdout_contains(format!(" {length} "));
        // WASI exposes the length but no host filesystem block count.
        #[cfg(all(unix, not(wasi_runner), not(target_os = "openbsd")))]
        {
            let bytes = scene.fixtures.metadata("file").blocks() * 512;
            let blocks = if flags.ends_with('k') {
                bytes.div_ceil(1024).to_string()
            } else if value == "si" && !flags.ends_with('h') {
                human_readable(bytes, SizeFormat::Decimal)
            } else {
                human_readable(bytes, SizeFormat::Binary)
            };
            assert!(result.stdout_str().starts_with(&format!("{blocks} ")));
        }
    }
}

#[test]
fn test_conditional_quote_alignment() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("'first");
    scene.fixtures.touch("plain");
    scene.fixtures.touch("with'quote");
    for (style, expected) in [
        ("literal", "'first  plain  with'quote\n"),
        ("escape", "'first  plain  with'quote\n"),
        ("shell", "\"'first\"   plain  \"with'quote\"\n"),
        ("c-maybe", "'first  plain  with'quote\n"),
    ] {
        scene
            .ucmd()
            .args(&["-C", "-T0", "-w80", "--quoting-style", style])
            .succeeds()
            .stdout_only(expected);
    }
}

#[cfg(unix)]
#[test]
fn test_c_maybe_aligns_only_inserted_quotes() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("'first");
    scene.fixtures.touch("line\nbreak");
    scene.fixtures.touch("plain");
    scene
        .ucmd()
        .args(&["-C", "-T0", "-w80", "--quoting-style=c-maybe"])
        .succeeds()
        .stdout_only(" 'first  \"line\\nbreak\"   plain\n");
    let result = scene
        .ucmd()
        .args(&["-l", "--quoting-style=c-maybe", "--time-style=+TIME"])
        .succeeds();
    result
        .stdout_contains("TIME  'first\n")
        .stdout_contains("TIME \"line\\nbreak\"\n")
        .stdout_contains("TIME  plain\n");
}

#[test]
fn test_large_name_sort_preserves_all_entries() {
    let scene = TestScenario::new(util_name!());
    let mut names: Vec<_> = (0..257).map(|i| format!("item{i:03}")).collect();
    for i in 0..names.len() {
        scene.fixtures.touch(&names[i * 71 % names.len()]);
    }
    for flag in ["-1", "-1r"] {
        scene
            .ucmd()
            .arg(flag)
            .succeeds()
            .stdout_only(format!("{}\n", names.join("\n")));
        names.reverse();
    }
}

#[cfg(unix)]
#[test]
fn test_embedded_line_breaks_in_names_and_headers() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.mkdir("line\nbreak");
    for (args, expected) in [
        (&["-R"][..], ".:\nline?break\n\n./line?break:\n"),
        (&["-1", "-w0"], "line?break\n"),
        (&["-C", "-w0"], "line\nbreak\n"),
        (&["-C", "-w80"], "line?break\n"),
        (&["--zero"], "line\nbreak\0"),
        (&["--quoting-style=shell"], "'line?break'\n"),
    ] {
        scene.ucmd().args(args).succeeds().stdout_only(expected);
    }
}
