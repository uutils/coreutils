// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (words) symdir somefakedir

use std::path::PathBuf;

use rstest::rstest;
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::UCommand;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_default() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.succeeds()
        .stdout_is(format!("{}\n", at.root_dir_resolved()));
}

#[test]
fn test_ignores_non_option_arguments() {
    // GNU pwd ignores non-option operands, warning on stderr but exiting 0.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("will-fail")
        .succeeds()
        .stdout_is(format!("{}\n", at.root_dir_resolved()))
        .stderr_is("pwd: ignoring non-option arguments\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_deleted_dir() {
    use std::process::Command;
    use uutests::util::TestScenario;
    use uutests::util_name;

    for replacement in ["deleted", "file"] {
        for flag in ["-L", "-P"] {
            let scene = TestScenario::new(util_name!());
            let output = Command::new("sh")
                .args([
                    "-c",
                    "mkdir \"$2\" && cd \"$2\" && rmdir \"$2\" && { [ \"$3\" = deleted ] || : > \"$2\"; } && exec \"$1\" pwd \"$4\"",
                    "sh",
                ])
                .arg(&scene.bin_path)
                .arg(scene.fixtures.plus("work"))
                .arg(replacement)
                .arg(flag)
                .env("LC_ALL", "C")
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(1));
            assert!(output.stdout.is_empty());
            assert_eq!(
                output.stderr,
                b"pwd: couldn't find directory entry in '..' with matching i-node\n"
            );
        }
    }
}

struct Env {
    ucmd: UCommand,
    #[cfg(not(windows))]
    root: String,
    subdir: String,
    symdir: String,
}

fn symlinked_env() -> Env {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("subdir");
    // Note: on Windows this requires admin permissions
    at.symlink_dir("subdir", "symdir");
    let root = PathBuf::from(at.root_dir_resolved());
    ucmd.current_dir(root.join("symdir"));
    #[cfg(not(windows))]
    ucmd.env("PWD", root.join("symdir"));
    Env {
        ucmd,
        #[cfg(not(windows))]
        root: root.to_string_lossy().into_owned(),
        subdir: root.join("subdir").to_string_lossy().into_owned(),
        symdir: root.join("symdir").to_string_lossy().into_owned(),
    }
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_symlinked_logical() {
    let mut env = symlinked_env();
    env.ucmd
        .arg("-L")
        .succeeds()
        .stdout_is(format!("{}\n", env.symdir));
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_symlinked_physical() {
    let mut env = symlinked_env();
    env.ucmd
        .arg("-P")
        .succeeds()
        .stdout_is(format!("{}\n", env.subdir));
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[rstest]
#[case::logical(&["-L", "-L"], true)]
#[case::physical(&["-P", "-P"], false)]
#[case::physical_then_logical(&["-P", "-L", "--logical"], true)]
#[case::logical_then_physical(&["-L", "-P", "--physical"], false)]
fn test_symlinked_repeated_option(#[case] args: &[&str], #[case] logical: bool) {
    let mut env = symlinked_env();
    let expected = if logical { env.symdir } else { env.subdir };
    env.ucmd
        .args(args)
        .succeeds()
        .stdout_is(format!("{expected}\n"));
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_symlinked_default() {
    let mut env = symlinked_env();
    env.ucmd.succeeds().stdout_is(format!("{}\n", env.subdir));
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_symlinked_default_posix() {
    let mut env = symlinked_env();
    env.ucmd
        .env("POSIXLY_CORRECT", "1")
        .succeeds()
        .stdout_is(format!("{}\n", env.symdir));
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_symlinked_default_posix_l() {
    let mut env = symlinked_env();
    env.ucmd
        .env("POSIXLY_CORRECT", "1")
        .arg("-L")
        .succeeds()
        .stdout_is(format!("{}\n", env.symdir));
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_symlinked_default_posix_p() {
    let mut env = symlinked_env();
    env.ucmd
        .env("POSIXLY_CORRECT", "1")
        .arg("-P")
        .succeeds()
        .stdout_is(format!("{}\n", env.subdir));
}

#[cfg(not(windows))]
pub mod untrustworthy_pwd_var {
    use std::path::Path;

    use super::*;

    #[uutests::wasi_ignore(GuestRootPathResolution)]
    #[test]
    fn test_nonexistent_logical() {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.arg("-L")
            .env("PWD", "/somefakedir")
            .succeeds()
            .stdout_is(format!("{}\n", at.root_dir_resolved()));
    }

    #[uutests::wasi_ignore(GuestRootPathResolution)]
    #[test]
    fn test_wrong_logical() {
        let mut env = symlinked_env();
        env.ucmd
            .arg("-L")
            .env("PWD", env.root)
            .succeeds()
            .stdout_is(format!("{}\n", env.subdir));
    }

    #[uutests::wasi_ignore(GuestRootPathResolution)]
    #[test]
    fn test_redundant_logical() {
        let mut env = symlinked_env();
        env.ucmd
            .arg("-L")
            .env("PWD", Path::new(&env.symdir).join("."))
            .succeeds()
            .stdout_is(format!("{}\n", env.subdir));
    }

    #[uutests::wasi_ignore(GuestRootPathResolution)]
    #[test]
    fn test_relative_logical() {
        let mut env = symlinked_env();
        env.ucmd
            .arg("-L")
            .env("PWD", ".")
            .succeeds()
            .stdout_is(format!("{}\n", env.subdir));
    }
}
