// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore readelf

use uutests::util::TestScenario;

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn hard_link_or_copy(src: &std::path::Path, dest: &std::path::Path) {
    if std::fs::hard_link(src, dest).is_err() {
        // Copy from a child process: a test forking while we held the copy open would make running it fail with ETXTBSY
        std::process::Command::new("cp")
            .arg(src)
            .arg(dest)
            .status()
            .unwrap();
    }
}

#[cfg(unix)]
use std::os::unix::fs::symlink as symlink_file;

// Use the ctor attribute to run this function before any tests
#[ctor::ctor(unsafe)]
fn init() {
    uutests::util::set_default_tests_binary("coreutils");
    // Print for debugging
    eprintln!(
        "UUTESTS_BINARY_PATH={}",
        uutests::util::try_get_tests_binary().unwrap_or("<not found>")
    );
}

#[test]
#[cfg(all(feature = "env", target_os = "linux", target_env = "gnu"))]
fn binary_name_protection() {
    let ts = TestScenario::new("env");
    let real_bin = ts.fixtures.plus("hard-env");
    hard_link_or_copy(&ts.bin_path, &real_bin);
    ts.ucmd()
        .arg("-a")
        .arg("hijacked")
        .arg(&real_bin)
        .arg("--version")
        .succeeds()
        .stdout_contains("coreutils");
}

#[test]
#[cfg(all(feature = "env", target_os = "linux", target_env = "gnu"))]
fn binary_name_shebang_symlink() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    let ts = TestScenario::new("env");
    let at = &ts.fixtures;
    let real_bin = at.plus("env");
    let symlink = at.plus("false");
    let script = at.plus("script.sh");
    hard_link_or_copy(&ts.bin_path, &real_bin);
    symlink_file(&real_bin, &symlink).unwrap();
    at.write(&script, &format!("#!{} echo\n", symlink.display()));
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    let output = std::process::Command::new(&script).output().unwrap();
    // the symlinked shebang `false` -> `env` mimics individual `env` binary
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("/script.sh"));
}

#[test]
#[cfg(all(feature = "true", target_os = "linux", target_env = "gnu"))]
fn binary_name_memfd() {
    use rustix::fs;
    use std::os::{fd::AsRawFd, unix::process::CommandExt};
    use std::process::Command;
    let ts = TestScenario::new("true");
    let fd = fs::memfd_create("a", fs::MemfdFlags::empty()).unwrap();
    let mut file = std::fs::File::from(fd);
    let mut source = std::fs::File::open(&ts.bin_path).unwrap();
    std::io::copy(&mut source, &mut file).unwrap();
    let raw_fd = file.as_raw_fd();
    // Use argv0 instead of memfd's name.
    assert!(
        Command::new(format!("/proc/self/fd/{raw_fd}"))
            .arg0("true")
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
#[cfg(all(feature = "true", target_os = "linux", target_env = "gnu"))]
fn binary_name_fexecve() {
    use std::process::Command;
    if std::env::var_os("FEXECVE_CHILD").is_some() {
        let coreutils = uutests::util::get_tests_binary();
        let file = std::fs::File::open(coreutils).unwrap();
        let empty_env: &[&std::ffi::CStr] = &[];
        nix::unistd::fexecve(&file, &[c"true"], empty_env).unwrap();
    }

    let res = Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("binary_name_fexecve")
        .env("FEXECVE_CHILD", "1")
        .output()
        .unwrap();

    assert_eq!(res.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&res.stdout);
    assert!(stdout.contains("running 1 test"), "{res:#?}");
    // fexecve replaces child. So we can not see the result.
    assert!(!stdout.contains("test result:"), "{res:#?}");
}

#[rstest::rstest]
fn test_coreutils_help_ignore_args(#[values("--h", "--he", "--hel", "--help", "-h")] flag: &str) {
    let scenario = TestScenario::new("help_ignoring_args");
    let output = std::process::Command::new(&scenario.bin_path)
        .arg(flag)
        .arg("---")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("(multi-call binary)")
    );
}

#[rstest::rstest]
fn test_coreutils_help_near_misses(#[values("--", "--hell", "--helps", "--helpless")] flag: &str) {
    let scenario = TestScenario::new("invalid_help");
    let output = std::process::Command::new(&scenario.bin_path)
        .arg(flag)
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains(&format!("unrecognized option '{flag}'"))
    );
}

#[test]
#[cfg(feature = "echo")]
fn test_coreutils_help_argument_is_forwarded() {
    TestScenario::new("echo")
        .ucmd()
        .arg("--hel")
        .succeeds()
        .stdout_only("--hel\n");
}

#[test]
#[cfg(feature = "ls")]
fn execution_phrase_double() {
    use std::process::Command;

    let scenario = TestScenario::new("ls");
    if !scenario.bin_path.exists() {
        println!("Skipping test: Binary not found at {:?}", scenario.bin_path);
        return;
    }
    let output = Command::new(&scenario.bin_path)
        .arg("ls")
        .arg("--some-invalid-arg")
        .env("LANG", "en_US.UTF-8")
        .output()
        .unwrap();
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains(&"Usage: ls".to_string())
    );
}

#[test]
#[ignore = "Test assumes error upon non-UTF8"]
#[cfg(feature = "sort")]
fn util_name_double() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };

    let scenario = TestScenario::new("sort");
    if !scenario.bin_path.exists() {
        println!("Skipping test: Binary not found at {:?}", scenario.bin_path);
        return;
    }
    let mut child = Command::new(&scenario.bin_path)
        .arg("sort")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // input invalid utf8 to cause an error
    child.stdin.take().unwrap().write_all(&[255]).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(String::from_utf8(output.stderr).unwrap().contains("sort: "));
}

#[test]
#[ignore = "Test assumes error upon non-UTF8"]
#[cfg(feature = "sort")]
#[cfg(unix)]
fn util_name_single() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };

    let scenario = TestScenario::new("sort");
    if !scenario.bin_path.exists() {
        println!("Skipping test: Binary not found at {:?}", scenario.bin_path);
        return;
    }

    symlink_file(&scenario.bin_path, scenario.fixtures.plus("uu-sort")).unwrap();
    let mut child = Command::new(scenario.fixtures.plus("uu-sort"))
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // input invalid utf8 to cause an error
    child.stdin.take().unwrap().write_all(&[255]).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(String::from_utf8(output.stderr).unwrap().contains(&format!(
        "{}: ",
        scenario.fixtures.plus("uu-sort").display()
    )));
}

#[test]
#[cfg(unix)]
fn util_invalid_name_help() {
    use std::process::Command;

    let scenario = TestScenario::new("invalid_name");
    if !scenario.bin_path.exists() {
        println!("Skipping test: Binary not found at {:?}", scenario.bin_path);
        return;
    }
    symlink_file(&scenario.bin_path, scenario.fixtures.plus("invalid_name")).unwrap();
    let code = Command::new(scenario.fixtures.plus("invalid_name"))
        .arg("--help")
        .status()
        .unwrap()
        .code();
    assert_eq!(code, Some(1));
}

#[test]
// The exact set of permitted filenames depends on many factors. Non-UTF-8 strings
// work on very few platforms, but linux works, especially because it also increases
// the likelihood that a filesystem is being used that supports non-UTF-8 filenames.
#[cfg(target_os = "linux")]
fn util_non_utf8_name_help() {
    // Make sure we don't crash even if the util name is invalid UTF-8.
    use std::{
        ffi::OsStr,
        os::unix::ffi::OsStrExt,
        process::{Command, Stdio},
    };

    let scenario = TestScenario::new("invalid_name");
    let non_utf8_path = scenario.fixtures.plus(OsStr::from_bytes(b"\xff"));
    if !scenario.bin_path.exists() {
        println!("Skipping test: Binary not found at {:?}", scenario.bin_path);
        return;
    }

    symlink_file(&scenario.bin_path, &non_utf8_path).unwrap();
    let child = Command::new(&non_utf8_path)
        .arg("--help")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stderr, b"");
    let output_str = String::from_utf8(output.stdout).unwrap();
    assert!(output_str.contains("(multi-call binary)"), "{output_str:?}");
    assert!(
        output_str.contains("Usage: <unknown binary name> [function "),
        "{output_str:?}"
    );
}

#[test]
#[cfg(unix)]
fn util_invalid_name_invalid_command() {
    use std::process::Command;

    let scenario = TestScenario::new("invalid_name");
    symlink_file(&scenario.bin_path, scenario.fixtures.plus("invalid_name")).unwrap();
    if !scenario.bin_path.exists() {
        println!("Skipping test: Binary not found at {:?}", scenario.bin_path);
        return;
    }

    let code = Command::new(scenario.fixtures.plus("invalid_name"))
        .status()
        .unwrap()
        .code();
    assert_eq!(code, Some(1));
}

#[test]
fn util_version() {
    use std::process::{Command, Stdio};

    let scenario = TestScenario::new("--version");
    if !scenario.bin_path.exists() {
        println!("Skipping test: Binary not found at {:?}", scenario.bin_path);
        return;
    }
    for arg in ["-V", "--version"] {
        let child = Command::new(&scenario.bin_path)
            .arg(arg)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stderr, b"");
        let output_str = String::from_utf8(output.stdout).unwrap();
        let ver = env!("CARGO_PKG_VERSION");
        assert_eq!(format!("coreutils {ver} (multi-call binary)\n"), output_str);
    }
}

#[test]
#[cfg(target_env = "musl")]
fn test_musl_no_dynamic_deps() {
    use std::process::Command;

    let scenario = TestScenario::new("test_musl_no_dynamic_deps");
    if !scenario.bin_path.exists() {
        println!("Skipping test: Binary not found at {:?}", scenario.bin_path);
        return;
    }

    let output = Command::new("readelf")
        .arg("-d")
        .arg(&scenario.bin_path)
        .output()
        .expect("Failed to run readelf");

    let stdout = String::from_utf8_lossy(&output.stdout);

    // Static binaries should have no NEEDED entries (dynamic library dependencies)
    assert!(
        !stdout.contains("NEEDED"),
        "Found dynamic dependencies in musl binary:\n{}",
        stdout
    );
}

#[test]
fn test_sorted_utils() {
    let s = TestScenario::new("list_sorted");
    let out = String::from_utf8(
        std::process::Command::new(&s.bin_path)
            .arg("--list")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(out.lines().filter(|s| !s.is_empty()).is_sorted());
}

#[cfg(all(target_os = "linux", target_env = "gnu", feature = "echo"))]
#[rstest::rstest]
#[case::relative_target_absolute_alias(false, false, false, true)]
#[case::relative_target_path_lookup(false, true, false, true)]
#[case::absolute_target_absolute_alias(true, false, false, true)]
#[case::absolute_target_path_lookup(true, true, false, true)]
#[case::relative_target_without_path(false, false, true, true)]
#[case::reject_symlink_chain(false, false, false, false)]
fn test_utility_alias_symlink_chain(
    #[case] absolute_target: bool,
    #[case] path_lookup: bool,
    #[case] unset_path: bool,
    #[case] real_binary_target: bool,
) {
    use std::os::unix::process::CommandExt;
    use std::process::Command;
    let scene = TestScenario::new("alias");
    let at = &scene.fixtures;
    at.mkdir("bin");
    if real_binary_target {
        hard_link_or_copy(&scene.bin_path, &at.plus("bin/echo"));
    } else {
        symlink_file(&scene.bin_path, at.plus("bin/echo")).unwrap();
    }
    let target = if absolute_target {
        at.plus("bin/echo")
    } else {
        std::path::PathBuf::from("bin/echo")
    };
    symlink_file(target, at.plus("dummy")).unwrap();
    let binary = if path_lookup {
        std::path::PathBuf::from("dummy")
    } else {
        at.plus("dummy")
    };
    let mut command = Command::new(binary);
    command.args(["hello", "world"]).current_dir(at.plus("bin"));
    if unset_path {
        command.arg0("dummy").env_remove("PATH");
    } else {
        command.env("PATH", at.root_dir_resolved());
    }
    let output = command.output().unwrap();
    if real_binary_target {
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"hello world\n");
        assert!(output.stderr.is_empty());
    } else {
        assert!(!output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty());
        // no check for stderr since we could improve error message
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[rstest::rstest]
#[case::direct(false)]
#[case::chain(true)]
fn test_utility_alias_rejects_unknown_target(#[case] chain: bool) {
    let scene = TestScenario::new("alias");
    let at = &scene.fixtures;
    let target = if chain {
        symlink_file(&scene.bin_path, at.plus("foo")).unwrap();
        at.plus("foo")
    } else {
        scene.bin_path.clone()
    };
    symlink_file(target, at.plus("dummy")).unwrap();
    let output = std::process::Command::new(at.plus("dummy"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(output.stderr, b"coreutils: unknown program 'dummy'\n");
}

#[test]
#[cfg(all(feature = "echo", feature = "true", feature = "false"))]
fn coreutils_prog_option() {
    use std::process::Command;
    let scene = TestScenario::new("dispatch");
    let output = Command::new(&scene.bin_path)
        .args(["--coreutils-prog=echo", "hello", "world"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"hello world\n");
    assert!(output.stderr.is_empty());
    for (name, expected) in [("true", 0), ("false", 1)] {
        let output = Command::new(&scene.bin_path)
            .arg(format!("--coreutils-prog={name}"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(expected), "{name}: {output:?}");
    }
    for name in ["missing_program", "", "--list", "--version"] {
        let output = Command::new(&scene.bin_path)
            .arg(format!("--coreutils-prog={name}"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(output.stdout.is_empty());
        let expected = if name.is_empty() {
            "coreutils: unknown program ''''\n".to_owned()
        } else {
            format!("coreutils: unknown program '{name}'\n")
        };
        assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
    }
}

#[test]
#[cfg(all(unix, feature = "true", feature = "ls"))]
fn recognized_name_takes_precedence_over_coreutils_prog() {
    let scene = TestScenario::new("dispatch");
    let true_path = scene.fixtures.plus("true");
    symlink_file(&scene.bin_path, &true_path).unwrap();

    scene
        .cmd(true_path)
        .arg("--coreutils-prog=ls")
        .succeeds()
        .no_output();
}

#[rstest::rstest]
#[case(&[])]
#[case(&["--help"])]
#[cfg(all(unix, feature = "true"))]
fn coreutils_prog_option_under_unknown_name(#[case] extra_args: &[&str]) {
    let scene = TestScenario::new("dispatch");
    let alias = scene.fixtures.plus("invalid_name");
    symlink_file(&scene.bin_path, &alias).unwrap();
    let output = std::process::Command::new(&alias)
        .arg("--coreutils-prog=true")
        .args(extra_args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        b"coreutils: unknown program 'invalid_name'\n"
    );
}

#[test]
#[cfg(feature = "ls")]
fn coreutils_prog_diagnostics_use_selected_name() {
    let scene = TestScenario::new("dispatch");
    let output = std::process::Command::new(&scene.bin_path)
        .args([
            "--coreutils-prog=ls",
            "/coreutils-nonexistent-diagnostic-path",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("ls:"));
}

// keep this test even if we dropped support of legacy kernel to avoid unnecessary syscall
#[test]
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn coreutils_kernel_6_3_lacks_prctl_bad_proc() {
    use std::process::Command;
    // Don't care about intentionally hijacked /proc/self/exe, but care about the case VM accidentally saw host's /proc
    let template = "mount -t tmpfs tmpfs /proc && mkdir -p /proc/self && ln -s /dev/null /proc/self/exe && strace -e trace=prctl -e fault=prctl {cmd} --version";
    if !Command::new("unshare")
        .args(["-rm", "sh", "-c"])
        .arg(template.replace("{cmd}", "strace"))
        .status()
        .is_ok_and(|s| s.success())
    {
        eprintln!("TEST SKIPPED: strace did not work under unshare");
        return;
    }
    let coreutils = uutests::util::get_tests_binary();
    let output = Command::new("unshare")
        .args(["-rm", "sh", "-c"])
        .arg(template.replace("{cmd}", coreutils))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}
