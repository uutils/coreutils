// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStringExt;
#[cfg(unix)]
use uutests::{at_and_ucmd, new_ucmd};

#[test]
#[cfg(unix)]
fn test_no_args() {
    new_ucmd!()
        .fails()
        .no_stdout()
        .stderr_contains("the following required arguments were not provided"); // clap provided message
}

#[test]
#[cfg(unix)]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
#[cfg(unix)]
fn test_default_mode() {
    // accept some reasonable default
    new_ucmd!().args(&["dir/file"]).succeeds().no_stdout();

    // accept non-portable chars
    new_ucmd!().args(&["dir#/$file"]).succeeds().no_stdout();

    // fail on empty path
    new_ucmd!()
        .args(&[""])
        .fails()
        .stderr_only("pathchk: '': No such file or directory\n");

    new_ucmd!().args(&["", ""]).fails().stderr_only(
        "pathchk: '': No such file or directory\n\
        pathchk: '': No such file or directory\n",
    );

    // fail on long path
    new_ucmd!()
        .args(&["dir".repeat(libc::PATH_MAX as usize + 1)])
        .fails()
        .no_stdout();

    // fail on long filename
    new_ucmd!()
        .args(&[format!(
            "dir/{}",
            "file".repeat(libc::FILENAME_MAX as usize + 1)
        )])
        .fails()
        .no_stdout();
}

#[test]
#[cfg(unix)]
fn test_posix_mode() {
    // accept some reasonable default
    new_ucmd!().args(&["-p", "dir/file"]).succeeds().no_stdout();

    // fail on long path
    new_ucmd!()
        .args(&["-p", "dir".repeat(libc::PATH_MAX as usize + 1).as_str()])
        .fails()
        .no_stdout();

    // _POSIX_PATH_MAX (256) includes the terminating null byte, so 255 bytes
    // is the longest portable file name
    new_ucmd!()
        .args(&["-p", &format!("{}a", "a/".repeat(127))])
        .succeeds()
        .no_output();
    let path = format!("{}ab", "a/".repeat(127));
    new_ucmd!()
        .args(&["-p", &path])
        .fails_with_code(1)
        .stderr_only(format!(
            "pathchk: limit 255 exceeded by length 256 of file name '{path}'\n"
        ));

    // fail on long filename
    new_ucmd!()
        .args(&[
            "-p",
            format!("dir/{}", "file".repeat(libc::FILENAME_MAX as usize + 1)).as_str(),
        ])
        .fails()
        .no_stdout();

    // fail on non-portable chars
    new_ucmd!().args(&["-p", "dir#/$file"]).fails().no_stdout();
}

#[test]
#[cfg(unix)]
fn test_posix_mode_does_not_look_up_path() {
    // -p only checks the name itself, so a path through a regular file is fine
    for flag in ["-p", "--portability"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("file");
        ucmd.args(&[flag, "file/x"]).succeeds().no_output();
    }
}

#[test]
#[cfg(unix)]
fn test_posix_special() {
    // accept some reasonable default
    new_ucmd!().args(&["-P", "dir/file"]).succeeds().no_stdout();

    // accept non-portable chars
    new_ucmd!()
        .args(&["-P", "dir#/$file"])
        .succeeds()
        .no_stdout();

    // accept non-leading hyphen
    new_ucmd!()
        .args(&["-P", "dir/file-name"])
        .succeeds()
        .no_stdout();

    // fail on long path
    new_ucmd!()
        .args(&["-P", "dir".repeat(libc::PATH_MAX as usize + 1).as_str()])
        .fails()
        .no_stdout();

    // fail on long filename
    new_ucmd!()
        .args(&[
            "-P",
            format!("dir/{}", "file".repeat(libc::FILENAME_MAX as usize + 1)).as_str(),
        ])
        .fails()
        .no_stdout();

    // fail on leading hyphen char
    new_ucmd!().args(&["-P", "dir/-file"]).fails().no_stdout();

    // fail on empty path
    new_ucmd!().args(&["-P", ""]).fails().no_stdout();
}

#[test]
#[cfg(unix)]
fn test_posix_all() {
    // accept some reasonable default
    new_ucmd!()
        .args(&["-p", "-P", "dir/file"])
        .succeeds()
        .no_stdout();

    // accept non-leading hyphen
    new_ucmd!()
        .args(&["-p", "-P", "dir/file-name"])
        .succeeds()
        .no_stdout();

    // fail on long path
    new_ucmd!()
        .args(&[
            "-p",
            "-P",
            "dir".repeat(libc::PATH_MAX as usize + 1).as_str(),
        ])
        .fails()
        .no_stdout();

    // fail on long filename
    new_ucmd!()
        .args(&[
            "-p",
            "-P",
            format!("dir/{}", "file".repeat(libc::FILENAME_MAX as usize + 1)).as_str(),
        ])
        .fails()
        .no_stdout();

    // fail on non-portable chars
    new_ucmd!()
        .args(&["-p", "-P", "dir#/$file"])
        .fails()
        .no_stdout();

    // fail on leading hyphen char
    new_ucmd!()
        .args(&["-p", "-P", "dir/-file"])
        .fails()
        .no_stdout();

    // fail on empty path
    new_ucmd!()
        .args(&["-p", "-P", ""])
        .fails()
        .stderr_only("pathchk: empty file name\n");
}

#[test]
#[cfg(unix)]
fn test_empty_path_portability_message() {
    // In every portability mode (-p, -P, --portability) GNU reports an empty
    // file name with the program-name prefix and before any filesystem check.
    for flag in ["-p", "-P", "--portability"] {
        new_ucmd!()
            .args(&[flag, ""])
            .fails()
            .stderr_only("pathchk: empty file name\n");
    }
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_pathchk_non_utf8_paths() {
    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    new_ucmd!().arg(&filename).succeeds();
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_not_a_directory_clean() {
    // https://github.com/uutils/coreutils/issues/13888
    new_ucmd!()
        .arg("/dev/full/")
        .fails()
        .stderr_is("pathchk: /dev/full/: Not a directory\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_default_mode_name_max_for_missing_directory() {
    // A component longer than the file system's NAME_MAX is reported even when
    // a directory above it does not exist yet, so lstat alone cannot catch it.
    const NAME_MAX: usize = 255;
    let long = "a".repeat(NAME_MAX + 1);
    let expected = format!(
        "pathchk: limit {NAME_MAX} exceeded by length {} of file name component '{long}'\n",
        NAME_MAX + 1
    );
    let relative = format!("missing/{long}");
    let absolute = format!("/missing-pathchk-dir/{long}");
    for args in [
        &[relative.as_str()][..],
        &[absolute.as_str()],
        &["-P", relative.as_str()],
        &["-P", absolute.as_str()],
    ] {
        new_ucmd!()
            .args(args)
            .fails_with_code(1)
            .stderr_only(&expected);
    }
    new_ucmd!()
        .arg(format!("missing/{}", "a".repeat(NAME_MAX)))
        .succeeds()
        .no_output();
    // When the name itself is too long for lstat, its error is reported instead.
    // musl spells strerror(ENAMETOOLONG) "Filename too long", unlike glibc.
    let too_long = if cfg!(target_env = "musl") {
        "Filename too long"
    } else {
        "File name too long"
    };
    new_ucmd!()
        .arg(&long)
        .fails_with_code(1)
        .stderr_only(format!("pathchk: {long}: {too_long}\n"));
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_default_mode_name_max_counts_raw_bytes() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let mut path = b"missing/".to_vec();
    path.extend([0xff; 255]);
    new_ucmd!()
        .arg(OsStr::from_bytes(&path))
        .succeeds()
        .no_output();
    path.push(0xff);
    new_ucmd!()
        .arg(OsStr::from_bytes(&path))
        .fails_with_code(1)
        .stderr_contains("limit 255 exceeded by length 256 of file name component");
}
