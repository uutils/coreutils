// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore readelf xffcoreutils FFFD xffecho

use uutests::util::TestScenario;

#[cfg(unix)]
use std::os::unix::fs::symlink as symlink_file;

fn hard_link_or_copy(src: &std::path::Path, dest: &std::path::Path) {
    if std::fs::hard_link(src, dest).is_err() {
        // Copy from a child process: a test forking while we held the copy open would make running it fail with ETXTBSY
        #[cfg(unix)]
        {
            let res = std::process::Command::new("cp")
                .arg(src)
                .arg(dest)
                .status()
                .unwrap();
            assert!(res.success(), "{res:?}");
        }
        #[cfg(not(unix))]
        std::fs::copy(src, dest).unwrap();
    }
}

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

#[rstest::rstest]
#[case("true.false", 1)]
#[case("false.true", 0)]
#[cfg(all(
    any(unix, windows),
    not(wasi_runner),
    feature = "true",
    feature = "false"
))]
fn test_util_name_with_dot(#[case] name: &str, #[case] exit_code: i32) {
    let ts = TestScenario::new(name);
    #[cfg(unix)]
    let name = ts.fixtures.plus(name);
    #[cfg(windows)]
    let name = ts.fixtures.plus(format!("{name}.exe"));
    hard_link_or_copy(&ts.bin_path, &name);

    ts.cmd(&name).run().code_is(exit_code).no_output();
}

#[rstest::rstest]
#[case("false")]
#[case("invalid")]
#[cfg(all(feature = "env", target_os = "linux"))]
fn binary_name_argv0_execfn_protection(#[case] execfn: &str) {
    let ts = TestScenario::new("env");
    let real_bin = ts.fixtures.plus("hard-env");
    let fake_execfn = ts.fixtures.plus(execfn);
    hard_link_or_copy(&ts.bin_path, &real_bin);
    symlink_file(&real_bin, &fake_execfn).unwrap();
    ts.ucmd()
        .arg("-a")
        .arg(format!("/usr/bin/{execfn}"))
        .arg(&fake_execfn)
        .arg("--version")
        .succeeds()
        .stdout_contains("env (uutils");
}

// The multicall `coreutils` binary already has the strongest AppArmor
// profile, so argv0 may safely select the utility.
#[test]
#[cfg(all(feature = "env", unix))]
fn binary_name_argv0_coreutils() {
    let ts = TestScenario::new("env");
    let coreutils = uutests::util::get_tests_binary();
    ts.ucmd()
        .arg("-a")
        .arg("env")
        .arg(coreutils)
        .arg("--version")
        .succeeds()
        .stdout_contains("env (uutils ");
}

#[rstest::rstest]
#[case::memfd(true, "/proc/self/fd", "true")] // /proc/self/exe points /memfd:
#[case::dev_fd_pointing_file(false, "/dev/fd", "not-false")] // /proc/self/exe points a real file
#[cfg(all(feature = "true", target_os = "linux"))]
fn binary_name_fd(#[case] use_memfd: bool, #[case] at_execfn_dir: &str, #[case] argv0: &str) {
    use std::os::{fd::AsRawFd, unix::process::CommandExt};
    use std::process::Command;
    let ts = TestScenario::new("true");
    let file = if use_memfd {
        let fd =
            rustix::fs::memfd_create("/usr/bin/false", rustix::fs::MemfdFlags::empty()).unwrap();
        let mut file = std::fs::File::from(fd);
        let mut source = std::fs::File::open(&ts.bin_path).unwrap();
        std::io::copy(&mut source, &mut file).unwrap();
        file
    } else {
        let real_bin = ts.fixtures.plus("hard-true");
        hard_link_or_copy(&ts.bin_path, &real_bin);
        std::fs::File::open(real_bin).unwrap()
    };
    let raw_fd = file.as_raw_fd();
    assert!(
        Command::new(format!("{at_execfn_dir}/{raw_fd}"))
            .arg0(argv0)
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
#[cfg(all(unix, feature = "env"))]
fn binary_name_argv0_slash() {
    let ts = TestScenario::new("env");
    ts.ucmd()
        .arg("-a")
        .arg("/")
        .arg(&ts.bin_path)
        .arg("env")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("coreutils: unknown program ''''\n");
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
fn util_invalid_name_help() {
    use std::process::Command;

    let scenario = TestScenario::new("invalid_name");
    hard_link_or_copy(&scenario.bin_path, &scenario.fixtures.plus("invalid_name"));
    let code = Command::new(scenario.fixtures.plus("invalid_name"))
        .arg("--help")
        .status()
        .unwrap()
        .code();
    assert_eq!(code, Some(1));
}

#[cfg(target_os = "linux")]
fn non_utf_with(name: &[u8], arg: &[u8]) -> std::process::Output {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    let ts = TestScenario::new("invalid_name");
    let path = ts.fixtures.plus(OsStr::from_bytes(name));
    symlink_file(&ts.bin_path, &path).unwrap();
    std::process::Command::new(&path)
        .arg(OsStr::from_bytes(arg))
        .output()
        .unwrap()
}

#[test]
#[cfg(target_os = "linux")]
fn util_non_utf8_option() {
    let output = non_utf_with(b"coreutils", b"--\xFFflag");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        "coreutils: unrecognized option '--\u{FFFD}flag'\n".as_bytes()
    );
}

#[test]
#[cfg(target_os = "linux")]
fn util_non_utf8_not_found() {
    let output = non_utf_with(b"\xff", b"--help");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(output.stderr, b"coreutils: unknown program '$'\\xFF''\n");
}

#[test]
#[cfg(target_os = "linux")]
fn util_non_utf8_prefix_help() {
    let output = non_utf_with(b"\xffcoreutils", b"--help");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stderr, b"");
    let output_str = String::from_utf8(output.stdout).unwrap();
    assert!(output_str.contains("(multi-call binary)"), "{output_str:?}");
    assert!(
        output_str.contains("Usage: \u{FFFD}coreutils [function [arguments...]]"),
        "{output_str:?}"
    );
}

#[test]
#[cfg(all(target_os = "linux", feature = "echo"))]
fn util_non_utf8_dispatch() {
    let output = non_utf_with(b"\xffecho", b"hello");
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout, "hello\n");
}

#[test]
fn util_invalid_name_invalid_command() {
    use std::process::Command;

    let scenario = TestScenario::new("invalid_name");
    hard_link_or_copy(&scenario.bin_path, &scenario.fixtures.plus("invalid_name"));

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

// even false is enabled, false  -> ... -> echo mimics individual echo binary if echo is installed as hardlink
#[cfg(all(target_os = "linux", feature = "echo"))]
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
    symlink_file(target, at.plus("not-false")).unwrap();
    let binary = if path_lookup {
        std::path::PathBuf::from("not-false")
    } else {
        at.plus("not-false")
    };
    let mut command = Command::new(binary);
    command.args(["hello", "world"]).current_dir(at.plus("bin"));
    if unset_path {
        command.arg0("not-false").env_remove("PATH");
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
#[cfg(all(feature = "cat", target_os = "linux"))]
fn coreutils_prog_thread_name() {
    let ts = TestScenario::new("cat");
    ts.ucmd()
        .arg("/proc/self/comm")
        .succeeds()
        .stdout_is("cat\n");
    ts.cmd(&ts.bin_path)
        .arg("--coreutils-prog=cat")
        .arg("/proc/self/comm")
        .succeeds()
        .stdout_is("cat\n");
    let hard = ts.fixtures.plus("cat");
    let symlink = ts.fixtures.plus("dummy");
    hard_link_or_copy(&ts.bin_path, &hard);
    symlink_file(&hard, &symlink).unwrap();
    ts.cmd(&symlink)
        .arg("/proc/self/comm")
        .succeeds()
        // like an individual binary, and avoid `prctl(2)`.
        .stdout_is("dummy\n");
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
#[cfg(all(feature = "true", feature = "ls"))]
fn recognized_name_takes_precedence_over_coreutils_prog() {
    let scene = TestScenario::new("dispatch");
    let true_path = scene.fixtures.plus("true");
    hard_link_or_copy(&scene.bin_path, &true_path);

    scene
        .cmd(true_path)
        .arg("--coreutils-prog=ls")
        .succeeds()
        .no_output();
}

#[rstest::rstest]
#[case(&[])]
#[case(&["--help"])]
#[cfg(feature = "true")]
fn coreutils_prog_option_under_unknown_name(#[case] extra_args: &[&str]) {
    let scene = TestScenario::new("dispatch");
    let alias = scene.fixtures.plus("invalid_name");
    hard_link_or_copy(&scene.bin_path, &alias);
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
fn coreutils_kernel_6_3_lacks_prctl_no_proc() {
    use std::process::Command;
    let template =
        "mount -t tmpfs tmpfs /proc && strace -e trace=prctl -e fault=prctl {cmd} --version";
    if !Command::new("unshare")
        .args(["-rm", "sh", "-c"])
        .arg(template.replace("{cmd}", "strace"))
        .status()
        .is_ok_and(|s| s.success())
    {
        eprintln!("TEST SKIPPED: strace did not work under unshare");
        return;
    }
    let ts = TestScenario::new("coreutils");
    ts.cmd("unshare")
        .args(&["-rm", "sh", "-c"])
        .arg(template.replace("{cmd}", &ts.bin_path.display().to_string()))
        .succeeds()
        .stdout_contains("(multi-call binary)");
}

#[test]
#[cfg(all(target_os = "linux", not(wasi_runner), feature = "true"))]
fn coreutils_use_argv0_when_real_name_is_broken() {
    let ts = TestScenario::new("coreutils");
    // When VM accidentally saw host's /proc/self/exe, we misunderstand that the binary has
    // an invalid name e.g. /usr/bin/qemu-system-x86_64 which is not an utility.
    let real = ts.fixtures.plus("qemu-system-x86_64");
    let symlink = ts.fixtures.plus("true");
    hard_link_or_copy(&ts.bin_path, &real);
    symlink_file(&real, &symlink).unwrap();
    // Fallback to argv0
    ts.cmd(&symlink).succeeds().no_output();
}

#[rstest::rstest]
#[case("true")]
#[case("uutrue")]
#[cfg(all(
    target_os = "linux",
    not(wasi_runner),
    feature = "cp",
    feature = "true"
))]
fn coreutils_usr_bin_no_readlink_fast_path(#[case] name: &str) {
    // /usr/bin/true does not `readlink(2)` `/proc/self/exe` since it is protected by package manager.
    // `GNUmakefile` with `LN=ln -s` installs symlinks.
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new("coreutils");
    let coreutils = &ts.bin_path.display();
    ts.cmd("unshare")
        .args(&["-rm", "sh", "-c"])
        .arg(format!("mount -t tmpfs tmpfs /usr/bin && {coreutils} cp {coreutils} /usr/bin/cp && cp -s /usr/bin/cp /usr/bin/{name} && /usr/bin/{name} --typo"))
        .succeeds();
}

#[test]
#[cfg(all(
    target_os = "linux",
    not(wasi_runner),
    feature = "mkdir",
    feature = "cp",
    feature = "true"
))]
fn coreutils_usr_bin_nest() {
    // /usr/bin/uu/true does not have fast-path like `/usr/bin/true`.
    // This is debatable limitation for secirity because root can change AppArmor polocy.
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new("coreutils");
    let coreutils = &ts.bin_path.display();
    ts.cmd("unshare")
        .args(&["-rm", "sh", "-c"])
        .arg(format!("mount -t tmpfs tmpfs /usr/bin && {coreutils} mkdir -p /usr/bin/uu && {coreutils} cp {coreutils} /usr/bin/cp && cp -s /usr/bin/cp /usr/bin/uu/true && /usr/bin/uu/true --typo"))
        .fails();
}
