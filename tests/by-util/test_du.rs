// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (paths) atim sublink subwords azerty azeaze xcwww azeaz amaz azea qzerty tazerty tsublink testfile1 testfile2 filelist fpath testdir testfile lxsc ramfs
// spell-checker:ignore selfref ELOOP smallfile xstrtoumax KOI newfstatat statx ENOENT EACCES

#[cfg(not(windows))]
use regex::Regex;
use rstest::rstest;

#[cfg(not(windows))]
use uutests::unwrap_or_return;
use uutests::util::TestScenario;
#[cfg(not(windows))]
use uutests::util::expected_result;
use uutests::{at_and_ucmd, new_ucmd, util_name};

#[cfg(not(target_os = "openbsd"))]
const SUB_DIR: &str = "subdir/deeper";
const SUB_DEEPER_DIR: &str = "subdir/deeper/deeper_dir";
const SUB_DIR_LINKS: &str = "subdir/links";
const SUB_DIR_LINKS_DEEPER_SYM_DIR: &str = "subdir/links/deeper_dir";
#[cfg(all(not(target_os = "android"), not(target_os = "openbsd")))]
const SUB_FILE: &str = "subdir/links/subwords.txt";
#[cfg(all(not(target_os = "android"), not(target_os = "openbsd")))]
const SUB_LINK: &str = "subdir/links/sublink.txt";

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_du_basics() {
    let ts = TestScenario::new(util_name!());

    let result = ts.ucmd().succeeds();

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let result_reference = unwrap_or_return!(expected_result(&ts, &[]));
        if result_reference.succeeded() {
            assert_eq!(result.stdout_str(), result_reference.stdout_str());
            return;
        }
    }
    du_basics(result.stdout_str());
}

#[cfg(target_vendor = "apple")]
fn du_basics(s: &str) {
    let answer = concat!(
        "4\t./subdir/deeper/deeper_dir\n",
        "8\t./subdir/deeper\n",
        "12\t./subdir/links\n",
        "20\t./subdir\n",
        "24\t.\n"
    );
    assert_eq!(s, answer);
}

#[cfg(windows)]
fn du_basics(s: &str) {
    let answer = concat!(
        "0\t.\\subdir\\deeper\\deeper_dir\n",
        "0\t.\\subdir\\deeper\n",
        "8\t.\\subdir\\links\n",
        "8\t.\\subdir\n",
        "8\t.\n"
    );
    assert_eq!(s, answer);
}

#[cfg(all(not(target_vendor = "apple"), not(target_os = "openbsd"), not(windows)))]
fn du_basics(s: &str) {
    let answer = concat!(
        "8\t./subdir/deeper/deeper_dir\n",
        "16\t./subdir/deeper\n",
        "16\t./subdir/links\n",
        "36\t./subdir\n",
        "44\t.\n"
    );
    assert_eq!(s, answer);
}

#[test]
fn test_all_summarize() {
    new_ucmd!().arg("-a").arg("-s").fails_with_code(1); //clap provided message
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_du_basics_subdir() {
    let ts = TestScenario::new(util_name!());

    let result = ts.ucmd().arg(SUB_DIR).succeeds();

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let result_reference = unwrap_or_return!(expected_result(&ts, &[SUB_DIR]));
        if result_reference.succeeded() {
            assert_eq!(result.stdout_str(), result_reference.stdout_str());
            return;
        }
    }
    du_basics_subdir(result.stdout_str());
}

#[cfg(target_vendor = "apple")]
fn du_basics_subdir(s: &str) {
    assert_eq!(s, "4\tsubdir/deeper/deeper_dir\n8\tsubdir/deeper\n");
}
#[cfg(windows)]
fn du_basics_subdir(s: &str) {
    assert_eq!(s, "0\tsubdir/deeper\\deeper_dir\n0\tsubdir/deeper\n");
}
#[cfg(target_os = "freebsd")]
fn du_basics_subdir(s: &str) {
    assert_eq!(s, "8\tsubdir/deeper/deeper_dir\n16\tsubdir/deeper\n");
}
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
fn du_basics_subdir(s: &str) {
    // MS-WSL linux has altered expected output
    if uutests::util::is_wsl_1() {
        assert_eq!(s, "0\tsubdir/deeper\n");
    } else {
        assert_eq!(s, "8\tsubdir/deeper\n");
    }
}

#[test]
fn test_du_invalid_size() {
    let args = &["block-size", "threshold"];
    let ts = TestScenario::new(util_name!());
    for s in args {
        ts.ucmd()
            .arg(format!("--{s}=1fb4t"))
            .arg("/tmp")
            .fails_with_code(1)
            .stderr_only(format!("du: invalid suffix in --{s} argument '1fb4t'\n"));
        ts.ucmd()
            .arg(format!("--{s}=x"))
            .arg("/tmp")
            .fails_with_code(1)
            .stderr_only(format!("du: invalid --{s} argument 'x'\n"));
        ts.ucmd()
            .arg(format!("--{s}=1Y"))
            .arg("/tmp")
            .fails_with_code(1)
            .stderr_only(format!("du: --{s} argument '1Y' too large\n"));
    }
}

#[test]
fn test_du_with_posixly_correct() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "a";

    at.mkdir(dir);
    at.write(format!("{dir}/file"), "some content");

    let expected = ts
        .ucmd()
        .arg(dir)
        .arg("--block-size=512")
        .succeeds()
        .stdout_move_str();

    let result = ts
        .ucmd()
        .arg(dir)
        .env("POSIXLY_CORRECT", "1")
        .succeeds()
        .stdout_move_str();

    assert_eq!(expected, result);
}

#[test]
fn test_du_time_style_empty() {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.mkdir("a");
    ts.ucmd()
        .args(&["--time", "--time-style=", "a"])
        .fails_with_code(1)
        .stderr_contains("du: invalid argument '' for 'time style'");
    ts.ucmd()
        .args(&["--time", "a"])
        .env("TIME_STYLE", "posix-")
        .fails_with_code(1)
        .stderr_contains("du: invalid argument '' for 'time style'");
}

#[rstest]
#[case::arg(&["--time", "--time-style=bogus", "a"], None)]
#[case::env(&["--time", "a"], Some("bogus"))]
fn test_du_invalid_time_style_has_no_help_hint(#[case] args: &[&str], #[case] env: Option<&str>) {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.mkdir("a");
    let mut cmd = ts.ucmd();
    if let Some(style) = env {
        cmd.env("TIME_STYLE", style);
    }
    cmd.args(args)
        .fails_with_code(1)
        .stderr_contains("du: invalid argument 'bogus' for 'time style'\n")
        // The message lists the valid styles itself, so the redundant
        // "Try ... for more information" hint was removed.
        .stderr_does_not_contain("for more information");
}

#[test]
fn test_du_zero_env_block_size() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "a";

    at.mkdir(dir);
    at.write(format!("{dir}/file"), "some content");

    let expected = ts
        .ucmd()
        .arg(dir)
        .arg("--block-size=1024")
        .succeeds()
        .stdout_move_str();

    let result = ts
        .ucmd()
        .arg(dir)
        .env("DU_BLOCK_SIZE", "0")
        .succeeds()
        .stdout_move_str();

    assert_eq!(expected, result);
}

#[test]
fn test_du_zero_env_block_size_hierarchy() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "a";

    at.mkdir(dir);
    at.write(format!("{dir}/file"), "some content");

    let expected = ts
        .ucmd()
        .arg(dir)
        .arg("--block-size=1024")
        .succeeds()
        .stdout_move_str();

    let result1 = ts
        .ucmd()
        .arg(dir)
        .env("BLOCK_SIZE", "1")
        .env("DU_BLOCK_SIZE", "0")
        .succeeds()
        .stdout_move_str();

    let result2 = ts
        .ucmd()
        .arg(dir)
        .env("BLOCK_SIZE", "1")
        .env("BLOCKSIZE", "1")
        .env("DU_BLOCK_SIZE", "0")
        .succeeds()
        .stdout_move_str();

    assert_eq!(expected, result1);
    assert_eq!(expected, result2);
}

#[test]
fn test_du_env_block_size_hierarchy() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "a";

    at.mkdir(dir);
    at.write(format!("{dir}/file"), "some content");

    let expected = ts
        .ucmd()
        .arg(dir)
        .arg("--block-size=1")
        .succeeds()
        .stdout_move_str();

    let result1 = ts
        .ucmd()
        .arg(dir)
        .env("BLOCK_SIZE", "0")
        .env("DU_BLOCK_SIZE", "1")
        .succeeds()
        .stdout_move_str();

    let result2 = ts
        .ucmd()
        .arg(dir)
        .env("BLOCK_SIZE", "1")
        .env("BLOCKSIZE", "0")
        .succeeds()
        .stdout_move_str();

    assert_eq!(expected, result1);
    assert_eq!(expected, result2);
}

#[rstest]
#[case(&["-k"], "5\tdata\n")]
#[case(&["-m"], "1\tdata\n")]
#[case(&["-b"], "4097\tdata\n")]
#[case(&["-h"], "4.1K\tdata\n")]
#[case(&["--block-size=1KiB"], "5\tdata\n")]
#[case(&["--block-size=2KiB"], "3\tdata\n")]
#[case(&["-BKiB", "-k"], "5\tdata\n")]
#[case(&["-k", "-BKiB"], "5KiB\tdata\n")]
#[case(&["-c", "-BKiB"], "5KiB\tdata\n5KiB\ttotal\n")]
fn test_du_block_size_display_overrides(#[case] args: &[&str], #[case] expected: &str) {
    let ts = TestScenario::new(util_name!());
    std::fs::File::create(ts.fixtures.plus("data"))
        .unwrap()
        .set_len(4097)
        .unwrap();
    ts.ucmd()
        .env("DU_BLOCK_SIZE", "KiB")
        .args(&["-A", "data"])
        .args(args)
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_du_invalid_block_size_env_fallback() {
    let ts = TestScenario::new(util_name!());
    std::fs::File::create(ts.fixtures.plus("data"))
        .unwrap()
        .set_len(4097)
        .unwrap();
    ts.ucmd()
        .env("DU_BLOCK_SIZE", "invalid")
        .env("BLOCK_SIZE", "KiB")
        .args(&["-A", "data"])
        .succeeds()
        .stdout_only("5\tdata\n");
}

#[rstest]
#[case("-BK", "1K")]
#[case("-Bk", "1K")]
#[case("-BKiB", "1KiB")]
#[case("-BkiB", "1KiB")]
#[case("-BM", "1M")]
#[case("-Bm", "1M")]
#[case("-B1M", "1")]
#[case("-B'M", "1M")]
#[case("-B'1M", "1")]
#[case("-BMiB", "1MiB")]
#[case("-BmiB", "1MiB")]
#[case("-BkB", "1kB")]
#[case("-BKB", "1kB")]
#[case("-BMB", "1MB")]
#[case("-BmB", "1MB")]
// 'D' selects powers of 1000 like 'B', but displays only the unit letter ('K'), not "kB".
#[case("-BkD", "1K")]
#[case("-BKD", "1K")]
#[case("-BmD", "1M")]
#[case("--block-size=KiB", "1KiB")]
#[case("--block-size=1KiB", "1")]
fn test_du_suffix_only_block_size(#[case] arg: &str, #[case] expected: &str) {
    let ts = TestScenario::new(util_name!());
    let file = "file";
    ts.fixtures.write(file, "x");

    ts.ucmd()
        .args(&[arg, "--apparent-size", file])
        .succeeds()
        .stdout_only(format!("{expected}\t{file}\n"));
}

#[rstest]
#[case("DU_BLOCK_SIZE", "M", "1M")]
#[case("BLOCK_SIZE", "KB", "1kB")]
#[case("BLOCKSIZE", "MiB", "1MiB")]
#[case("DU_BLOCK_SIZE", "'KiB", "1KiB")]
#[case("DU_BLOCK_SIZE", "'1KiB", "1")]
#[case("DU_BLOCK_SIZE", "1M", "1")]
#[case("BLOCK_SIZE", "1KB", "1")]
#[case("BLOCKSIZE", "1MiB", "1")]
fn test_du_suffix_only_block_size_env(
    #[case] var: &str,
    #[case] value: &str,
    #[case] expected: &str,
) {
    let ts = TestScenario::new(util_name!());
    let file = "file";
    ts.fixtures.write(file, "x");

    ts.ucmd()
        .env(var, value)
        .args(&["--apparent-size", file])
        .succeeds()
        .stdout_only(format!("{expected}\t{file}\n"));
}

#[rstest]
#[case(0, "-BKiB", "0KiB")]
#[case(1023, "-BKiB", "1KiB")]
#[case(1024, "-BKiB", "1KiB")]
#[case(1025, "-BKiB", "2KiB")]
#[case(1024 * 12_345 + 17, "-BKiB", "12346KiB")]
#[case(1025, "-B1KiB", "2")]
#[case(999, "-BkB", "1kB")]
#[case(1000, "-BkB", "1kB")]
#[case(1001, "-BkB", "2kB")]
// 'D' uses powers of 1000 (1001 -> 2), while displaying 'K' instead of "kB".
#[case(1001, "-BkD", "2K")]
#[case(1_000_000, "-BMB", "1MB")]
#[case(1_000_001, "-BMB", "2MB")]
#[case(1_048_576, "-BM", "1M")]
#[case(1_048_577, "-BM", "2M")]
// The C locale has no grouping separator.
#[case(2_500_000, "-B'KiB", "2442KiB")]
#[case(2_500_000, "-B'1KiB", "2442")]
fn test_du_suffix_only_block_size_rounding(
    #[case] len: u64,
    #[case] arg: &str,
    #[case] expected: &str,
) {
    let ts = TestScenario::new(util_name!());
    let file = "data";
    let fpath = ts.fixtures.plus(file);
    std::fs::File::create(&fpath).unwrap().set_len(len).unwrap();
    ts.ucmd()
        .args(&["-A", arg, file])
        .succeeds()
        .stdout_only(format!("{expected}\t{file}\n"));
}

// The C library of these systems may use another separator than ICU does.
// Same list as `libc_grouping_separator` in src/uucore/build.rs, minus glibc.
#[cfg(not(any(
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "illumos",
    target_os = "solaris"
)))]
#[rstest]
#[case::unit("fr_FR.UTF-8", "UTF-8", "'KiB", "2\u{202f}442KiB".as_bytes())]
#[case::number("fr_FR.UTF-8", "UTF-8", "'1KiB", "2\u{202f}442".as_bytes())]
#[case::latin1("fr_FR", "ISO-8859-1", "'KiB", b"2\xa0442KiB")]
#[cfg_attr(wasi_runner, ignore = "WASI: locale env vars not propagated")]
fn test_du_block_size_locale_grouping(
    #[case] locale: &str,
    #[case] charmap: &str,
    #[case] block_size: &str,
    #[case] expected: &[u8],
) {
    // glibc reads the separator from the installed locale, ICU needs none.
    let installed = !cfg!(all(target_os = "linux", not(target_env = "musl")))
        || std::process::Command::new("locale")
            .env("LC_ALL", locale)
            .arg("charmap")
            .output()
            .is_ok_and(|output| {
                output.status.success()
                    && output.stderr.is_empty()
                    && String::from_utf8_lossy(&output.stdout).trim() == charmap
            });
    if !installed {
        println!("test skipped: {locale} is not installed");
        return;
    }
    let ts = TestScenario::new(util_name!());
    ts.fixtures.make_file("plum").set_len(2_500_000).unwrap();

    let mut line = expected.to_vec();
    line.extend_from_slice(b"\tplum\n");
    ts.ucmd()
        .args(&["--apparent-size", "-B", block_size, "plum"])
        .env("LC_ALL", locale)
        .succeeds()
        .stdout_only_bytes(&line);
    ts.ucmd()
        .args(&["--apparent-size", "plum"])
        .env("LC_ALL", locale)
        .env("BLOCK_SIZE", block_size)
        .succeeds()
        .stdout_only_bytes(&line);
}

#[cfg(all(target_os = "linux", not(target_env = "musl")))]
#[test]
fn test_du_block_size_grouping_in_locale_encoding() {
    // The no-break space is 0x9A in KOI8-R, not the Latin-1 0xA0.
    test_du_block_size_locale_grouping("ru_RU.KOI8-R", "KOI8-R", "'KiB", b"2\x9a442KiB");
}

#[test]
fn test_du_binary_block_size() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "a";

    at.mkdir(dir);
    let fpath = at.plus(format!("{dir}/file"));
    std::fs::File::create(&fpath)
        .expect("cannot create test file")
        .set_len(100_000)
        .expect("cannot set file size");

    let test_cases = [
        ("0b1", "1"),
        ("0b10100", "20"),
        ("0b1000000000", "512"),
        ("0b10K", "2K"),
    ];

    for (binary, decimal) in test_cases {
        let decimal = ts
            .ucmd()
            .arg(dir)
            .arg(format!("--block-size={decimal}"))
            .succeeds()
            .stdout_move_str();

        let binary = ts
            .ucmd()
            .arg(dir)
            .arg(format!("--block-size={binary}"))
            .succeeds()
            .stdout_move_str();

        assert_eq!(
            decimal, binary,
            "Binary {binary} should equal decimal {decimal}"
        );
    }
}

#[test]
fn test_du_binary_env_block_size() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "a";

    at.mkdir(dir);
    let fpath = at.plus(format!("{dir}/file"));
    std::fs::File::create(&fpath)
        .expect("cannot create test file")
        .set_len(100_000)
        .expect("cannot set file size");

    let expected = ts
        .ucmd()
        .arg(dir)
        .arg("--block-size=1024")
        .succeeds()
        .stdout_move_str();

    let result = ts
        .ucmd()
        .arg(dir)
        .env("DU_BLOCK_SIZE", "0b10000000000")
        .succeeds()
        .stdout_move_str();

    assert_eq!(expected, result);
}

#[test]
fn test_du_invalid_binary_size() {
    let ts = TestScenario::new(util_name!());

    ts.ucmd()
        .arg("--block-size=0b123")
        .arg("/tmp")
        .fails_with_code(1)
        .stderr_only("du: invalid suffix in --block-size argument '0b123'\n");

    ts.ucmd()
        .arg("--threshold=0b123")
        .arg("/tmp")
        .fails_with_code(1)
        .stderr_only("du: invalid suffix in --threshold argument '0b123'\n");
}

#[test]
fn test_du_invalid_env_block_size_stops_lookup() {
    // When DU_BLOCK_SIZE is set but invalid, it should stop the lookup
    // and use the default block size — not fall through to BLOCK_SIZE.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "a";

    at.mkdir(dir);
    at.write(format!("{dir}/file"), "some content");

    let default_output = ts
        .ucmd()
        .arg(dir)
        .arg("--block-size=1024")
        .succeeds()
        .stdout_move_str();

    // Invalid DU_BLOCK_SIZE should use default (1024), not BLOCK_SIZE=1
    let result = ts
        .ucmd()
        .arg(dir)
        .env("DU_BLOCK_SIZE", "invalid")
        .env("BLOCK_SIZE", "1")
        .succeeds()
        .stdout_move_str();

    assert_eq!(default_output, result);

    // Empty DU_BLOCK_SIZE should also use default
    let result = ts
        .ucmd()
        .arg(dir)
        .env("DU_BLOCK_SIZE", "")
        .env("BLOCK_SIZE", "1")
        .succeeds()
        .stdout_move_str();

    assert_eq!(default_output, result);
}

#[test]
fn test_du_posixly_correct_default() {
    // With POSIXLY_CORRECT and no block size env vars, default is 512
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "a";

    at.mkdir(dir);
    at.write(format!("{dir}/file"), "some content");

    let expected = ts
        .ucmd()
        .arg(dir)
        .arg("--block-size=512")
        .succeeds()
        .stdout_move_str();

    let result = ts
        .ucmd()
        .arg(dir)
        .env("POSIXLY_CORRECT", "1")
        .succeeds()
        .stdout_move_str();

    assert_eq!(expected, result);
}

#[test]
fn test_du_binary_edge_cases() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("foo", "test");

    ts.ucmd()
        .arg("-B0b")
        .arg("foo")
        .fails()
        .stderr_only("du: invalid --block-size argument '0b'\n");

    ts.ucmd()
        .arg("-B0B")
        .arg("foo")
        .fails()
        .stderr_only("du: invalid suffix in --block-size argument '0B'\n");

    ts.ucmd()
        .arg("--block-size=0b1111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111")
        .arg("foo")
        .fails_with_code(1)
        .stderr_contains("too large");
}

#[test]
fn test_du_non_existing_files() {
    new_ucmd!()
        .arg("non_existing_a")
        .arg("non_existing_b")
        .fails()
        .stderr_only(concat!(
            "du: cannot access 'non_existing_a': No such file or directory\n",
            "du: cannot access 'non_existing_b': No such file or directory\n"
        ));
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_du_soft_link() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Create the directory and file structure explicitly for this test
    at.mkdir_all("subdir/links");
    at.write("subdir/links/subwords.txt", &"hello world\n".repeat(100));
    at.symlink_file("subdir/links/subwords.txt", "subdir/links/sublink.txt");

    let result = ts.ucmd().arg("subdir/links").succeeds();

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let result_reference = unwrap_or_return!(expected_result(&ts, &["subdir/links"]));
        if result_reference.succeeded() {
            assert_eq!(result.stdout_str(), result_reference.stdout_str());
            return;
        }
    }

    let s = result.stdout_str();
    println!("Output: {s}");

    // Helper closure to assert output matches one of the valid sizes
    #[cfg(any(target_vendor = "apple", windows, target_os = "freebsd"))]
    let assert_valid_size = |output: &str, valid_sizes: &[&str]| {
        assert!(
            valid_sizes.contains(&output),
            "Expected one of {valid_sizes:?}, got {output}"
        );
    };

    #[cfg(target_vendor = "apple")]
    {
        // 'macos' host variants may have `du` output variation for soft links
        let valid_sizes = [
            "8\tsubdir/links\n",
            "12\tsubdir/links\n",
            "16\tsubdir/links\n",
        ];
        assert_valid_size(s, &valid_sizes);
    }

    #[cfg(windows)]
    {
        let valid_sizes = ["4\tsubdir/links\n", "8\tsubdir/links\n"];
        assert_valid_size(s, &valid_sizes);
    }

    #[cfg(target_os = "freebsd")]
    {
        // FreeBSD may have different block allocations depending on filesystem
        // Accept both common sizes
        let valid_sizes = ["12\tsubdir/links\n", "16\tsubdir/links\n"];
        assert_valid_size(s, &valid_sizes);
    }

    #[cfg(all(not(target_vendor = "apple"), not(target_os = "freebsd"), not(windows)))]
    {
        // MS-WSL linux has altered expected output
        if uutests::util::is_wsl_1() {
            assert_eq!(s, "8\tsubdir/links\n");
        } else {
            assert_eq!(s, "16\tsubdir/links\n");
        }
    }
}

#[cfg(all(not(target_os = "android"), not(target_os = "openbsd")))]
#[test]
fn test_du_hard_link() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.hard_link(SUB_FILE, SUB_LINK);

    let result = ts.ucmd().arg(SUB_DIR_LINKS).succeeds();

    #[cfg(target_os = "linux")]
    {
        let result_reference = unwrap_or_return!(expected_result(&ts, &[SUB_DIR_LINKS]));
        if result_reference.succeeded() {
            assert_eq!(result.stdout_str(), result_reference.stdout_str());
            return;
        }
    }
    // We do not double count hard links as the inodes are identical
    du_hard_link(result.stdout_str());
}

#[cfg(target_vendor = "apple")]
fn du_hard_link(s: &str) {
    assert_eq!(s, "12\tsubdir/links\n");
}
#[cfg(windows)]
fn du_hard_link(s: &str) {
    assert_eq!(s, "8\tsubdir/links\n");
}
#[cfg(target_os = "freebsd")]
fn du_hard_link(s: &str) {
    assert_eq!(s, "16\tsubdir/links\n");
}
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(target_os = "android"),
    not(windows)
))]
fn du_hard_link(s: &str) {
    // MS-WSL linux has altered expected output
    if uutests::util::is_wsl_1() {
        assert_eq!(s, "8\tsubdir/links\n");
    } else {
        assert_eq!(s, "16\tsubdir/links\n");
    }
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_du_d_flag() {
    let ts = TestScenario::new(util_name!());

    let result = ts.ucmd().arg("-d1").succeeds();

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let result_reference = unwrap_or_return!(expected_result(&ts, &["-d1"]));
        if result_reference.succeeded() {
            assert_eq!(result.stdout_str(), result_reference.stdout_str());
            return;
        }
    }
    du_d_flag(result.stdout_str());
}

#[cfg(target_vendor = "apple")]
fn du_d_flag(s: &str) {
    assert_eq!(s, "20\t./subdir\n24\t.\n");
}
#[cfg(windows)]
fn du_d_flag(s: &str) {
    assert_eq!(s, "8\t.\\subdir\n8\t.\n");
}
#[cfg(target_os = "freebsd")]
fn du_d_flag(s: &str) {
    assert_eq!(s, "36\t./subdir\n44\t.\n");
}
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
fn du_d_flag(s: &str) {
    // MS-WSL linux has altered expected output
    if uutests::util::is_wsl_1() {
        assert_eq!(s, "8\t./subdir\n8\t.\n");
    } else {
        assert_eq!(s, "28\t./subdir\n36\t.\n");
    }
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_du_dereference() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.symlink_dir(SUB_DEEPER_DIR, SUB_DIR_LINKS_DEEPER_SYM_DIR);

    let result = ts.ucmd().arg("-L").arg(SUB_DIR_LINKS).succeeds();

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let result_reference = unwrap_or_return!(expected_result(&ts, &["-L", SUB_DIR_LINKS]));

        if result_reference.succeeded() {
            assert_eq!(result.stdout_str(), result_reference.stdout_str());
            return;
        }
    }

    du_dereference(result.stdout_str());
}

#[cfg(not(windows))]
#[test]
fn test_du_dereference_args() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir");
    at.write("dir/file-ignore1", "azeaze");
    at.write("dir/file-ignore2", "amaz?ng");
    at.symlink_dir("dir", "sublink");

    for arg in ["-D", "-H", "--dereference-args"] {
        let result = ts.ucmd().arg(arg).arg("-s").arg("sublink").succeeds();
        let stdout = result.stdout_str();

        assert!(!stdout.starts_with('0'));
        assert!(stdout.contains("sublink"));
    }

    // Without the option
    let result = ts.ucmd().arg("-s").arg("sublink").succeeds();
    result.stdout_contains("0\tsublink\n");
}

#[cfg(not(windows))]
#[test]
fn test_du_symlink_dir_operand_trailing_slash() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir");
    at.write("dir/file", "content");
    at.symlink_dir("dir", "link");

    // The trailing slash resolves the symlink even without -D, as in GNU du.
    ts.ucmd()
        .arg("-a")
        .arg("link/")
        .succeeds()
        .stdout_contains("link/file\n");
}

#[cfg(target_vendor = "apple")]
fn du_dereference(s: &str) {
    assert_eq!(s, "4\tsubdir/links/deeper_dir\n16\tsubdir/links\n");
}
#[cfg(windows)]
fn du_dereference(s: &str) {
    assert_eq!(s, "0\tsubdir/links\\deeper_dir\n8\tsubdir/links\n");
}
#[cfg(target_os = "freebsd")]
fn du_dereference(s: &str) {
    assert_eq!(s, "8\tsubdir/links/deeper_dir\n24\tsubdir/links\n");
}
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
fn du_dereference(s: &str) {
    // MS-WSL linux has altered expected output
    if uutests::util::is_wsl_1() {
        assert_eq!(s, "0\tsubdir/links/deeper_dir\n8\tsubdir/links\n");
    } else {
        assert_eq!(s, "8\tsubdir/links/deeper_dir\n24\tsubdir/links\n");
    }
}

#[cfg(not(any(
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd",
    windows
)))]
#[test]
fn test_du_no_dereference() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "a_dir";
    let symlink = "symlink";

    at.mkdir(dir);
    at.symlink_dir(dir, symlink);

    for arg in ["-P", "--no-dereference"] {
        ts.ucmd()
            .arg(arg)
            .succeeds()
            .stdout_contains(dir)
            .stdout_does_not_contain(symlink);

        // ensure no-dereference "wins"
        ts.ucmd()
            .arg("--dereference")
            .arg(arg)
            .succeeds()
            .stdout_contains(dir)
            .stdout_does_not_contain(symlink);

        // ensure dereference "wins"
        let result = ts.ucmd().arg(arg).arg("--dereference").succeeds();

        #[cfg(target_os = "linux")]
        {
            let result_reference = unwrap_or_return!(expected_result(&ts, &[arg, "--dereference"]));

            if result_reference.succeeded() {
                assert_eq!(result.stdout_str(), result_reference.stdout_str());
            }
        }

        #[cfg(not(target_os = "linux"))]
        result.stdout_contains(symlink).stdout_does_not_contain(dir);
    }
}

#[test]
fn test_du_inodes_basic() {
    let ts = TestScenario::new(util_name!());
    let result = ts.ucmd().arg("--inodes").succeeds();

    #[cfg(not(windows))]
    {
        let result_reference = unwrap_or_return!(expected_result(&ts, &["--inodes"]));
        assert_eq!(result.stdout_str(), result_reference.stdout_str());
    }

    #[cfg(windows)]
    assert_eq!(
        result.stdout_str(),
        concat!(
            "2\t.\\subdir\\deeper\\deeper_dir\n",
            "4\t.\\subdir\\deeper\n",
            "3\t.\\subdir\\links\n",
            "8\t.\\subdir\n",
            "11\t.\n",
        )
    );
}

#[test]
fn test_du_inodes() {
    let ts = TestScenario::new(util_name!());

    ts.ucmd()
        .arg("--summarize")
        .arg("--inodes")
        .succeeds()
        .stdout_only("11\t.\n");

    let result = ts.ucmd().arg("--separate-dirs").arg("--inodes").succeeds();

    #[cfg(windows)]
    result.stdout_contains("3\t.\\subdir\\links\n");
    #[cfg(not(windows))]
    result.stdout_contains("3\t./subdir/links\n");
    result.stdout_contains("3\t.\n");

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let result_reference =
            unwrap_or_return!(expected_result(&ts, &["--separate-dirs", "--inodes"]));
        assert_eq!(result.stdout_str(), result_reference.stdout_str());
    }
}

#[cfg(not(target_os = "android"))]
#[test]
fn test_du_inodes_with_count_links() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir");
    at.touch("dir/file");
    at.hard_link("dir/file", "dir/hard_link_a");
    at.hard_link("dir/file", "dir/hard_link_b");

    // ensure the hard links are not counted without --count-links
    ts.ucmd()
        .arg("--inodes")
        .arg("dir")
        .succeeds()
        .stdout_is("2\tdir\n");

    for arg in ["-l", "--count-links"] {
        ts.ucmd()
            .arg("--inodes")
            .arg(arg)
            .arg("dir")
            .succeeds()
            .stdout_is("4\tdir\n");
    }
}

#[cfg(not(target_os = "android"))]
#[test]
fn test_du_inodes_with_count_links_all() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("d");
    at.mkdir("d/d");
    at.touch("d/f");
    at.hard_link("d/f", "d/h");

    let result = ts.ucmd().arg("--inodes").arg("-al").arg("d").succeeds();
    result.no_stderr();

    let mut result_seq: Vec<String> = result
        .stdout_str()
        .split('\n')
        .filter(|x| !x.is_empty())
        .map(|x| x.parse().unwrap())
        .collect();
    result_seq.sort_unstable();
    #[cfg(windows)]
    assert_eq!(result_seq, ["1\td\\d", "1\td\\f", "1\td\\h", "4\td"]);
    #[cfg(not(windows))]
    assert_eq!(result_seq, ["1\td/d", "1\td/f", "1\td/h", "4\td"]);
}

#[cfg(not(target_os = "android"))]
#[test]
fn test_du_count_links_hardlinks_separately() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir");
    at.touch("dir/file");
    at.hard_link("dir/file", "dir/hard_link");

    let result_without_l = ts.ucmd().arg("-b").arg("dir").succeeds();
    let size_without_l: u64 = result_without_l
        .stdout_str()
        .split('\t')
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap();

    for arg in ["-l", "--count-links"] {
        let result_with_l = ts.ucmd().arg("-b").arg(arg).arg("dir").succeeds();
        let size_with_l: u64 = result_with_l
            .stdout_str()
            .split('\t')
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap();

        assert!(
            size_with_l >= size_without_l,
            "With {arg}, size ({size_with_l}) should be >= size without -l ({size_without_l})"
        );
    }
}

#[test]
fn test_du_h_flag_empty_file() {
    new_ucmd!()
        .arg("-h")
        .arg("empty.txt")
        .succeeds()
        .stdout_only("0\tempty.txt\n");
}

#[test]
fn test_du_h_precision() {
    let test_cases = [
        (133_456_345, "128M"),
        (12 * 1024 * 1024, "12M"),
        (8500, "8.4K"),
    ];

    for &(test_len, expected_output) in &test_cases {
        let (at, mut ucmd) = at_and_ucmd!();

        let fpath = at.plus("test.txt");
        std::fs::File::create(&fpath)
            .expect("cannot create test file")
            .set_len(test_len)
            .expect("cannot truncate test len to size");
        ucmd.arg("-h")
            .arg("--apparent-size")
            .arg(&fpath)
            .succeeds()
            .stdout_only(format!("{expected_output}\t{}\n", fpath.to_string_lossy()));
    }
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_du_h_locale_decimal_separator() {
    for (locale, expected) in [("fr_FR.UTF-8", "8,4K"), ("C", "8.4K")] {
        let (at, mut ucmd) = at_and_ucmd!();

        let fpath = at.plus("test.txt");
        std::fs::File::create(&fpath)
            .expect("cannot create test file")
            .set_len(8500)
            .expect("cannot truncate test len to size");
        ucmd.env("LC_ALL", locale)
            .arg("-h")
            .arg("--apparent-size")
            .arg(&fpath)
            .succeeds()
            .stdout_only(format!("{expected}\t{}\n", fpath.to_string_lossy()));
    }
}

#[allow(clippy::too_many_lines)]
#[cfg(feature = "touch")]
#[test]
fn test_du_time() {
    use regex::Regex;

    let ts = TestScenario::new(util_name!());

    // du --time formats the timestamp according to the local timezone. We set the TZ
    // environment variable to UTC in the commands below to ensure consistent outputs
    // and test results regardless of the timezone of the machine this test runs in.

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-a")
        .arg("-t")
        .arg("201505150000")
        .arg("date_test")
        .succeeds();

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("201606160000")
        .arg("date_test")
        .succeeds();

    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16 00:00\tdate_test\n");

    // long-iso (same as default)
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("--time-style=long-iso")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16 00:00\tdate_test\n");

    // full-iso
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("--time-style=full-iso")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16 00:00:00.000000000 +0000\tdate_test\n");

    // iso
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("--time-style=iso")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16\tdate_test\n");

    // custom +FORMAT
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("--time-style=+%Y__%H")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016__00\tdate_test\n");

    // ls has special handling for new line in format, du doesn't.
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("--time-style=+%Y_\n_%H")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016_\n_00\tdate_test\n");

    // Time style can also be setup from environment
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .env("TIME_STYLE", "full-iso")
        .arg("--time")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16 00:00:00.000000000 +0000\tdate_test\n");

    // For compatibility reason, we also allow posix- prefix.
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .env("TIME_STYLE", "posix-full-iso")
        .arg("--time")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16 00:00:00.000000000 +0000\tdate_test\n");

    // ... and we strip content after a new line
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .env("TIME_STYLE", "+XXX\nYYY")
        .arg("--time")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\tXXX\tdate_test\n");

    // ... and we ignore "locale", fall back to full-iso.
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .env("TIME_STYLE", "locale")
        .arg("--time")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16 00:00\tdate_test\n");

    // Command line option takes precedence
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .env("TIME_STYLE", "full-iso")
        .arg("--time")
        .arg("--time-style=iso")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16\tdate_test\n");

    for argument in ["--time=atime", "--time=atim", "--time=a"] {
        let result = ts
            .ucmd()
            .env("TZ", "UTC")
            .arg(argument)
            .arg("date_test")
            .succeeds();
        result.stdout_only("0\t2015-05-15 00:00\tdate_test\n");
    }

    // Change (and birth) times can't be easily modified, so we just do a regex
    let re_change_birth =
        Regex::new(r"0\t[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}\tdate_test").unwrap();
    let result = ts.ucmd().arg("--time=ctime").arg("date_test").succeeds();
    #[cfg(windows)]
    result.stdout_only("0\t???\tdate_test\n"); // ctime not supported on Windows
    #[cfg(not(windows))]
    result.stdout_matches(&re_change_birth);

    if birth_supported() {
        let result = ts.ucmd().arg("--time=birth").arg("date_test").succeeds();
        result.stdout_matches(&re_change_birth);
    }
}

#[cfg(feature = "touch")]
fn birth_supported() -> bool {
    let ts = TestScenario::new(util_name!());
    let m = match std::fs::metadata(&ts.fixtures.subdir) {
        Ok(m) => m,
        Err(e) => panic!("{e}"),
    };
    m.created().is_ok()
}

#[cfg(feature = "touch")]
#[test]
fn test_du_time_directory() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("d");
    at.touch("d/old");

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("202001010000")
        .arg(at.plus("d/old"))
        .succeeds();

    at.touch("d/new");

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("202301010000")
        .arg(at.plus("d/new"))
        .succeeds();

    // Backdate dir mtime to 2019-01-01 so the aggregated max comes from a child
    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("201901010000")
        .arg(at.plus("d"))
        .succeeds();

    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("d/old")
        .succeeds();

    result.stdout_only("0\t2020-01-01 00:00\td/old\n");

    let result = ts.ucmd().env("TZ", "UTC").arg("--time").arg("d").succeeds();
    let stdout = result.stdout_str();

    assert!(
        stdout.contains("2023-01-01 00:00"),
        "wrong time in: {stdout}"
    );
    assert!(stdout.contains("\td\n"), "missing dir entry: {stdout}");

    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("-a")
        .arg("d")
        .succeeds();
    let stdout = result.stdout_str();

    #[cfg(not(windows))]
    {
        assert!(stdout.contains("2020-01-01 00:00\td/old\n"), "{stdout}");
        assert!(stdout.contains("2023-01-01 00:00\td/new\n"), "{stdout}");
    }
    #[cfg(windows)]
    {
        assert!(stdout.contains("2020-01-01 00:00\td\\old\n"), "{stdout}");
        assert!(stdout.contains("2023-01-01 00:00\td\\new\n"), "{stdout}");
    }
    assert!(stdout.contains("2023-01-01 00:00\td\n"), "{stdout}");
}

#[cfg(feature = "touch")]
#[test]
fn test_du_time_directory_nested() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("d/sub");
    at.touch("d/old");

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("202001010000")
        .arg(at.plus("d/old"))
        .succeeds();

    at.touch("d/sub/new");

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("202301010000")
        .arg(at.plus("d/sub/new"))
        .succeeds();

    // Backdate dir mtime to 2019-01-01 so the aggregated max comes from a child
    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("201901010000")
        .arg(at.plus("d/sub"))
        .succeeds();

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("201901010000")
        .arg(at.plus("d"))
        .succeeds();

    // The root directory should show the max time from its subtree
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("-a")
        .arg("d")
        .succeeds();
    let stdout = result.stdout_str();

    #[cfg(not(windows))]
    {
        assert!(stdout.contains("2020-01-01 00:00\td/old\n"), "{stdout}");
        assert!(stdout.contains("2023-01-01 00:00\td/sub/new\n"), "{stdout}");
        assert!(stdout.contains("2023-01-01 00:00\td/sub\n"), "{stdout}");
    }
    #[cfg(windows)]
    {
        assert!(stdout.contains("2020-01-01 00:00\td\\old\n"), "{stdout}");
        assert!(
            stdout.contains("2023-01-01 00:00\td\\sub\\new\n"),
            "{stdout}"
        );
        assert!(stdout.contains("2023-01-01 00:00\td\\sub\n"), "{stdout}");
    }
    assert!(stdout.contains("2023-01-01 00:00\td\n"), "{stdout}");
}

#[cfg(feature = "touch")]
#[test]
fn test_du_time_atime() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.touch("f");

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-a")
        .arg("-t")
        .arg("202201010000")
        .arg(at.plus("f"))
        .succeeds();

    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time=atime")
        .arg("f")
        .succeeds();
    result.stdout_only("0\t2022-01-01 00:00\tf\n");
}

#[cfg(feature = "touch")]
#[test]
fn test_du_time_unaffected_by_exclude() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("d");
    at.touch("d/keep");
    at.touch("d/ignore");

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("202001010000")
        .arg(at.plus("d/keep"))
        .succeeds();

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("202301010000")
        .arg(at.plus("d/ignore"))
        .succeeds();

    // Backdate dir mtime to 2019-01-01 so the aggregated max comes from a child
    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("201901010000")
        .arg(at.plus("d"))
        .succeeds();

    // Exclude "ignore" so the reported time for "d" should reflect only "keep"'s mtime
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("--exclude=ignore")
        .arg("d")
        .succeeds();
    let stdout = result.stdout_str();

    assert!(
        stdout.contains("2020-01-01 00:00"),
        "wrong time in: {stdout}"
    );
    assert!(stdout.contains("\td\n"), "missing dir entry: {stdout}");
}

/// `du -S -c` still totals every directory. `--separate-dirs` only changes
/// the per-directory figure; the grand total keeps subdirectory usage.
#[test]
fn test_du_total_separate_dirs_includes_subdirectories() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("d/sub");
    at.write("d/a.txt", "aaaaaaaa");
    at.write("d/sub/nested.txt", "bbbb");

    #[cfg(not(windows))]
    let sub = "d/sub";
    #[cfg(windows)]
    let sub = "d\\sub";

    let args = ["-b", "--separate-dirs", "--total", "d"];
    ts.ucmd()
        .args(&args)
        .succeeds()
        .stdout_only(format!("4\t{sub}\n8\td\n12\ttotal\n"));
    assert_du_matches_gnu(&ts, &args);

    // `--max-depth=0` hides the subdirectory line, but its bytes stay in the total.
    let args = ["-b", "-S", "-c", "-d", "0", "d"];
    ts.ucmd()
        .args(&args)
        .succeeds()
        .stdout_only("8\td\n12\ttotal\n");
    assert_du_matches_gnu(&ts, &args);

    // Without -S the top entry already includes the subdirectory, so the total
    // must not add it a second time.
    let args = ["-b", "--total", "d"];
    ts.ucmd()
        .args(&args)
        .succeeds()
        .stdout_only(format!("4\t{sub}\n12\td\n12\ttotal\n"));
    assert_du_matches_gnu(&ts, &args);

    // `-a` lists files, which are already counted in their directory.
    let args = ["-b", "-S", "-a", "-c", "d"];
    let result = ts.ucmd().args(&args).succeeds();
    let total = result.stdout_str().lines().next_back().unwrap();
    assert_eq!(
        total,
        "12\ttotal",
        "file lines double-counted: {}",
        result.stdout_str()
    );
    assert_du_matches_gnu(&ts, &args);
}

/// Block size is applied to the summed byte count, not to each directory line.
#[test]
fn test_du_total_separate_dirs_block_size() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("d/sub");
    at.write("d/a.txt", "aa");
    at.write("d/sub/nested.txt", "bb");

    #[cfg(not(windows))]
    let sub = "d/sub";
    #[cfg(windows)]
    let sub = "d\\sub";

    // ceil(2/3) = 1 per directory, ceil(4/3) = 2 for the total.
    let args = ["--apparent-size", "-B", "3", "-S", "-c", "d"];
    ts.ucmd()
        .args(&args)
        .succeeds()
        .stdout_only(format!("1\t{sub}\n1\td\n2\ttotal\n"));
    assert_du_matches_gnu(&ts, &args);
}

#[cfg(not(windows))]
fn assert_du_matches_gnu(ts: &TestScenario, args: &[&str]) {
    let result = ts.ucmd().args(args).succeeds();
    let reference = unwrap_or_return!(expected_result(ts, args));
    if reference.succeeded() {
        assert_eq!(result.stdout_str(), reference.stdout_str());
        assert_eq!(result.stderr_str(), reference.stderr_str());
    }
}

#[cfg(windows)]
fn assert_du_matches_gnu(_ts: &TestScenario, _args: &[&str]) {}

#[cfg(feature = "touch")]
#[test]
fn test_du_total_time_column() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("d/sub");
    at.write("d/old.txt", "a");
    at.write("d/sub/new.txt", "b");

    for path in ["d/old.txt", "d", "d/sub"] {
        ts.ccmd("touch")
            .env("TZ", "UTC")
            .args(&["-m", "-t", "202001010000"])
            .arg(at.plus(path))
            .succeeds();
    }
    ts.ccmd("touch")
        .env("TZ", "UTC")
        .args(&["-m", "-t", "202403011800"])
        .arg(at.plus("d/sub/new.txt"))
        .succeeds();

    #[cfg(not(windows))]
    let sub = "d/sub";
    #[cfg(windows)]
    let sub = "d\\sub";

    let args = ["-b", "--time", "--total", "d"];
    ts.ucmd()
        .env("TZ", "UTC")
        .args(&args)
        .succeeds()
        .stdout_only(format!(
            "1\t2024-03-01 18:00\t{sub}\n2\t2024-03-01 18:00\td\n2\t2024-03-01 18:00\ttotal\n"
        ));
    assert_du_matches_gnu(&ts, &args);

    let args = ["-b", "--time", "--time-style=iso", "-c", "d"];
    ts.ucmd()
        .env("TZ", "UTC")
        .args(&args)
        .succeeds()
        .stdout_only(format!(
            "1\t2024-03-01\t{sub}\n2\t2024-03-01\td\n2\t2024-03-01\ttotal\n"
        ));
    assert_du_matches_gnu(&ts, &args);

    let args = ["-b", "--time", "--time-style=full-iso", "-c", "d"];
    ts.ucmd()
        .env("TZ", "UTC")
        .args(&args)
        .succeeds()
        .stdout_only(format!(
            "1\t2024-03-01 18:00:00.000000000 +0000\t{sub}\n\
             2\t2024-03-01 18:00:00.000000000 +0000\td\n\
             2\t2024-03-01 18:00:00.000000000 +0000\ttotal\n"
        ));
    assert_du_matches_gnu(&ts, &args);

    // -S keeps the subdirectory's newer mtime off the top line, but the total
    // still uses the newest time in the tree. `--max-depth=0` hides the sub line.
    let args = ["-b", "--time", "-S", "-c", "-d", "0", "d"];
    ts.ucmd()
        .env("TZ", "UTC")
        .args(&args)
        .succeeds()
        .stdout_only("1\t2020-01-01 00:00\td\n2\t2024-03-01 18:00\ttotal\n");
    assert_du_matches_gnu(&ts, &args);
}

#[cfg(feature = "touch")]
#[test]
fn test_du_total_time_atime_ctime() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("file", "z");
    ts.ccmd("touch")
        .env("TZ", "UTC")
        .args(&["-a", "-t", "201505150000"])
        .arg(at.plus("file"))
        .succeeds();
    ts.ccmd("touch")
        .env("TZ", "UTC")
        .args(&["-m", "-t", "201606160000"])
        .arg(at.plus("file"))
        .succeeds();

    let args = ["-b", "--time=atime", "--total", "file"];
    ts.ucmd()
        .env("TZ", "UTC")
        .args(&args)
        .succeeds()
        .stdout_only("1\t2015-05-15 00:00\tfile\n1\t2015-05-15 00:00\ttotal\n");
    assert_du_matches_gnu(&ts, &args);

    // ctime cannot be set from touch. The total line carries the same stamp.
    let args = ["-b", "--time=ctime", "-c", "file"];
    let result = ts.ucmd().env("TZ", "UTC").args(&args).succeeds();
    #[cfg(windows)]
    result.stdout_only("1\t???\tfile\n1\t1970-01-01 00:00\ttotal\n");
    #[cfg(not(windows))]
    {
        let lines: Vec<&str> = result.stdout_str().lines().collect();
        assert_eq!(lines.len(), 2, "{}", result.stdout_str());
        let file_time = lines[0].split('\t').nth(1).unwrap();
        assert_eq!(
            lines[1].split('\t').collect::<Vec<_>>(),
            ["1", file_time, "total"],
            "{}",
            result.stdout_str()
        );
        assert_du_matches_gnu(&ts, &args);
    }
}

#[cfg(feature = "touch")]
#[test]
fn test_du_total_time_before_epoch() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // The file keeps its pre-1970 mtime. The total does not move backward.
    at.write("old", "x");
    ts.ccmd("touch")
        .env("TZ", "UTC")
        .args(&["-m", "-t", "196001011200"])
        .arg(at.plus("old"))
        .succeeds();
    let args = ["-b", "--time", "-c", "old"];
    ts.ucmd()
        .env("TZ", "UTC")
        .args(&args)
        .succeeds()
        .stdout_only("1\t1960-01-01 12:00\told\n1\t1970-01-01 00:00\ttotal\n");
    assert_du_matches_gnu(&ts, &args);

    // A path that cannot be statted still prints the epoch on the total line.
    ts.ucmd()
        .env("TZ", "UTC")
        .args(&["--time", "-c", "missing"])
        .fails()
        .stdout_is("0\t1970-01-01 00:00\ttotal\n")
        .stderr_contains("cannot access 'missing'");
}

#[cfg(not(any(windows, target_os = "openbsd")))]
#[cfg(feature = "chmod")]
#[test]
fn test_du_no_permission() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all(SUB_DIR_LINKS);

    ts.ccmd("chmod").arg("-r").arg(SUB_DIR_LINKS).succeeds();

    let result = ts.ucmd().arg(SUB_DIR_LINKS).fails();
    result.stderr_contains("du: cannot read directory 'subdir/links': Permission denied");

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let result_reference = unwrap_or_return!(expected_result(&ts, &[SUB_DIR_LINKS]));
        if result_reference
            .stderr_str()
            .contains("du: cannot read directory 'subdir/links': Permission denied")
        {
            assert_eq!(result.stdout_str(), result_reference.stdout_str());
            return;
        }
    }
    #[cfg(not(target_vendor = "apple"))]
    assert_eq!(result.stdout_str(), "4\tsubdir/links\n");
    #[cfg(target_vendor = "apple")]
    assert_eq!(result.stdout_str(), "0\tsubdir/links\n");
}

#[cfg(not(windows))]
#[cfg(feature = "chmod")]
#[test]
fn test_du_no_exec_permission() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("d/no-x/y");

    ts.ccmd("chmod").arg("u=rw").arg("d/no-x").succeeds();

    let result = ts.ucmd().arg("d/no-x").fails();
    result.stderr_contains("du: cannot access 'd/no-x/y': Permission denied");
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_du_one_file_system() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Create the directory structure explicitly for this test
    at.mkdir_all("subdir/deeper/deeper_dir");
    at.write("subdir/deeper/deeper_dir/deeper_words.txt", "hello world");
    at.write("subdir/deeper/words.txt", "world");

    let result = ts.ucmd().arg("-x").arg("subdir/deeper").succeeds();

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let result_reference = unwrap_or_return!(expected_result(&ts, &["-x", "subdir/deeper"]));
        if result_reference.succeeded() {
            assert_eq!(result.stdout_str(), result_reference.stdout_str());
            return;
        }
    }
    du_basics_subdir(result.stdout_str());
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_du_one_file_system_counts_skipped_directory_as_operand() {
    use std::os::unix::fs::MetadataExt;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("local");
    let other = unwrap_or_return!(tempfile::tempdir_in("/dev/shm"));
    if at.plus("local").metadata().unwrap().dev() == other.path().metadata().unwrap().dev() {
        return; // The test needs two filesystems.
    }
    std::fs::write(other.path().join("file"), "data").unwrap();
    // With -L this crosses the same device boundary as a nested mount.
    at.symlink_dir(other.path(), "local/mounted");

    ts.ucmd()
        .args(&["-Lxsc", "--inodes", "local", "local/mounted"])
        .succeeds()
        .stdout_only("1\tlocal\n2\tlocal/mounted\n3\ttotal\n");
}

#[test]
#[cfg(target_os = "linux")]
fn test_du_one_file_system_skips_bind_mounted_file() {
    use std::process::Command;
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir_all("tree");
    at.mkdir("ramfs");
    at.write("tree/here", "kept");
    at.touch("tree/target");

    // Mount a tmpfs, then bind one of its files over tree/target.
    let script = "{ mount -t tmpfs none ramfs && echo away > ramfs/file \
                    && mount --bind ramfs/file tree/target; } || exit 99
                  exec \"$1\" du -x --inodes tree";
    let output = Command::new("unshare")
        .args(["-rm", "sh", "-c", script, "sh"])
        .arg(&ts.bin_path)
        .current_dir(at.as_string())
        .output()
        .unwrap();
    if output.status.code() == Some(99) {
        println!("TEST SKIPPED: could not bind mount a file");
        return;
    }
    // The directory and "here" are counted, the mounted file is not.
    assert_eq!(String::from_utf8_lossy(&output.stdout), "2\ttree\n");
    assert!(output.status.success());
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_du_one_file_system_skips_file_on_other_device() {
    use std::os::unix::fs::MetadataExt;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("tree");
    at.write("tree/here", "kept");
    let other = unwrap_or_return!(tempfile::tempdir_in("/dev/shm"));
    let tree_dev = at.plus("tree").metadata().unwrap().dev();
    // Some overlay filesystems give files another device than their directory.
    if tree_dev == other.path().metadata().unwrap().dev()
        || tree_dev != at.plus("tree/here").metadata().unwrap().dev()
    {
        return; // The test needs two filesystems.
    }
    let away = other.path().join("away");
    std::fs::write(&away, "skipped").unwrap();
    at.symlink_file(&away, "tree/elsewhere");

    // The directory and "here" are counted, the file reached through -L is not.
    ts.ucmd()
        .args(&["-Lx", "--inodes", "tree"])
        .succeeds()
        .stdout_only("2\ttree\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_du_one_file_system_skips_dereferenced_file() {
    use std::os::unix::fs::MetadataExt;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("local");
    let other = unwrap_or_return!(tempfile::tempdir_in("/dev/shm"));
    if at.plus("local").metadata().unwrap().dev() == other.path().metadata().unwrap().dev() {
        return; // The test needs two filesystems.
    }
    let file = other.path().join("file");
    std::fs::write(&file, "other").unwrap();
    at.write("local/file", "local");
    at.symlink_file(file, "local/link");

    ts.ucmd()
        .args(&["-Laxb", "local", "local/link"])
        .succeeds()
        .stdout_only("5\tlocal/file\n5\tlocal\n5\tlocal/link\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_du_one_file_system_counts_skipped_mount_without_dereference() {
    use std::fs;
    use std::os::unix::fs::MetadataExt;

    let dev = unwrap_or_return!(fs::metadata("/dev"));
    let shm = unwrap_or_return!(fs::symlink_metadata("/dev/shm"));
    if !shm.is_dir() || dev.dev() == shm.dev() {
        return; // The test needs a real mount under /dev.
    }

    // Count just the two directory inodes, independent of the host's devices
    // and shared memory contents.
    let mut cmd = new_ucmd!();
    cmd.args(&["-xsc", "--inodes", "--exclude=/dev/shm/*"]);
    for entry in fs::read_dir("/dev").unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() != "shm" {
            cmd.arg("--exclude")
                .arg(glob::Pattern::escape(&entry.path().to_string_lossy()));
        }
    }
    cmd.args(&["/dev", "/dev/shm"])
        .succeeds()
        .stdout_only("1\t/dev\n1\t/dev/shm\n2\ttotal\n");
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_du_threshold() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Create the directory structure explicitly for this test
    at.mkdir_all("subdir/links");
    at.mkdir_all("subdir/deeper/deeper_dir");
    // Create files with specific sizes to test threshold
    at.write("subdir/links/bigfile.txt", &"x".repeat(10000)); // ~10K file
    at.write("subdir/deeper/deeper_dir/smallfile.txt", "small"); // small file

    let threshold = "10K";

    ts.ucmd()
        .arg("--apparent-size")
        .arg(format!("--threshold={threshold}"))
        .succeeds()
        .stdout_contains("links")
        .stdout_does_not_contain("deeper_dir");

    ts.ucmd()
        .arg("--apparent-size")
        .arg(format!("--threshold=-{threshold}"))
        .succeeds()
        .stdout_does_not_contain("links")
        .stdout_contains("deeper_dir");
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_du_binary_threshold() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("subdir/links");
    at.mkdir_all("subdir/deeper/deeper_dir");
    at.write("subdir/links/bigfile.txt", &"x".repeat(10000));
    at.write("subdir/deeper/deeper_dir/smallfile.txt", "small");

    let threshold_bin = "0b10011100010000";

    ts.ucmd()
        .arg("--apparent-size")
        .arg(format!("--threshold={threshold_bin}"))
        .succeeds()
        .stdout_contains("links")
        .stdout_does_not_contain("deeper_dir");
}

#[test]
fn test_du_invalid_threshold() {
    let ts = TestScenario::new(util_name!());

    let threshold = "-0";

    ts.ucmd().arg(format!("--threshold={threshold}")).fails();
}

/// GNU du hands `--threshold` to `xstrtoumax` without trimming, so a padded
/// value is rejected rather than read as the size it surrounds.
#[test]
fn test_du_threshold_with_leading_whitespace() {
    new_ucmd!()
        .arg("--threshold=  -1K")
        .fails()
        .stderr_only("du: invalid --threshold argument '  -1K'\n");
}

#[test]
fn test_du_threshold_error_handling() {
    // Test missing threshold value
    new_ucmd!()
        .arg("--threshold")
        .fails()
        .stderr_contains(
            "error: a value is required for '--threshold <SIZE>' but none was supplied",
        )
        .stderr_contains("For more information, try '--help'.");
}

#[test]
fn test_du_apparent_size() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all("a/b");

    at.write("a/b/file1", "foo");
    at.write("a/b/file2", "foobar");

    let result = ucmd.args(&["--apparent-size", "--all", "a"]).succeeds();

    #[cfg(not(windows))]
    {
        result.stdout_contains_line("1\ta/b/file2");
        result.stdout_contains_line("1\ta/b/file1");
        result.stdout_contains_line("1\ta/b");
        result.stdout_contains_line("1\ta");
    }

    #[cfg(windows)]
    {
        result.stdout_contains_line("1\ta\\b\\file2");
        result.stdout_contains_line("1\ta\\b\\file1");
        result.stdout_contains_line("1\ta\\b");
        result.stdout_contains_line("1\ta");
    }
}

#[test]
fn test_du_bytes() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all("a/b");

    at.write("a/b/file1", "foo");
    at.write("a/b/file2", "foobar");

    let result = ucmd.args(&["--bytes", "--all", "a"]).succeeds();

    #[cfg(not(windows))]
    {
        result.stdout_contains_line("6\ta/b/file2");
        result.stdout_contains_line("3\ta/b/file1");
        result.stdout_contains_line("9\ta/b");
        result.stdout_contains_line("9\ta");
    }

    #[cfg(windows)]
    {
        result.stdout_contains_line("6\ta\\b\\file2");
        result.stdout_contains_line("3\ta\\b\\file1");
        result.stdout_contains_line("9\ta\\b");
        result.stdout_contains_line("9\ta");
    }
}

#[test]
fn test_du_exclude() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.symlink_dir(SUB_DEEPER_DIR, SUB_DIR_LINKS_DEEPER_SYM_DIR);
    at.mkdir_all(SUB_DIR_LINKS);

    ts.ucmd()
        .arg("--exclude=subdir")
        .arg(SUB_DEEPER_DIR)
        .succeeds()
        .stdout_contains("subdir/deeper/deeper_dir");
    ts.ucmd()
        .arg("--exclude=subdir")
        .arg("subdir")
        .succeeds()
        .no_output();
    ts.ucmd()
        .arg("--exclude=subdir")
        .arg("--verbose")
        .arg("subdir")
        .succeeds()
        .stdout_contains("'subdir' ignored");
}

#[test]
// Disable on Windows because we are looking for /
// And the tests would be more complex if we have to support \ too
#[cfg(not(windows))]
fn test_du_exclude_2() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("azerty/xcwww/azeaze");

    let result = ts.ucmd().arg("azerty").succeeds();

    let path_regexp = r"(.*)azerty/xcwww/azeaze(.*)azerty/xcwww(.*)azerty";
    let re = Regex::new(path_regexp).unwrap();
    assert!(re.is_match(result.stdout_str().replace('\n', "").trim()));

    // Exact match
    ts.ucmd()
        .arg("--exclude=azeaze")
        .arg("azerty")
        .succeeds()
        .stdout_does_not_contain("azerty/xcwww/azeaze");
    // Partial match and NOT a glob
    ts.ucmd()
        .arg("--exclude=azeaz")
        .arg("azerty")
        .succeeds()
        .stdout_contains("azerty/xcwww/azeaze");
    // Partial match and a various glob
    ts.ucmd()
        .arg("--exclude=azea?")
        .arg("azerty")
        .succeeds()
        .stdout_contains("azerty/xcwww/azeaze");
    ts.ucmd()
        .arg("--exclude=azea{z,b}")
        .arg("azerty")
        .succeeds()
        .stdout_contains("azerty/xcwww/azeaze");
    ts.ucmd()
        .arg("--exclude=azea*")
        .arg("azerty")
        .succeeds()
        .stdout_does_not_contain("azerty/xcwww/azeaze");
    ts.ucmd()
        .arg("--exclude=azeaz?")
        .arg("azerty")
        .succeeds()
        .stdout_does_not_contain("azerty/xcwww/azeaze");
}

#[test]
// Disable on Windows because we are looking for /
// And the tests would be more complex if we have to support \ too
#[cfg(not(windows))]
fn test_du_exclude_mix() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("file-ignore1", "azeaze");
    at.write("file-ignore2", "amaz?ng");

    at.mkdir_all("azerty/xcwww/azeaze");
    at.mkdir_all("azerty/xcwww/qzerty");
    at.mkdir_all("azerty/xcwww/amazing");

    ts.ucmd()
        .arg("azerty")
        .succeeds()
        .stdout_contains("azerty/xcwww/azeaze");
    ts.ucmd()
        .arg("--exclude=azeaze")
        .arg("azerty")
        .succeeds()
        .stdout_does_not_contain("azerty/xcwww/azeaze");

    // Just exclude one file name
    let result = ts.ucmd().arg("--exclude=qzerty").arg("azerty").succeeds();
    assert!(!result.stdout_str().contains("qzerty"));
    assert!(result.stdout_str().contains("azerty"));
    assert!(result.stdout_str().contains("xcwww"));

    // Exclude from file
    let result = ts
        .ucmd()
        .arg("--exclude-from=file-ignore1")
        .arg("azerty")
        .succeeds();
    assert!(!result.stdout_str().contains("azeaze"));
    assert!(result.stdout_str().contains("qzerty"));
    assert!(result.stdout_str().contains("xcwww"));

    // Mix two files and string
    let result = ts
        .ucmd()
        .arg("--exclude=qzerty")
        .arg("--exclude-from=file-ignore1")
        .arg("--exclude-from=file-ignore2")
        .arg("azerty")
        .succeeds();
    assert!(!result.stdout_str().contains("amazing"));
    assert!(!result.stdout_str().contains("qzerty"));
    assert!(!result.stdout_str().contains("azeaze"));
    assert!(result.stdout_str().contains("xcwww"));
}

#[test]
// Disable on Windows because we are looking for /
// And the tests would be more complex if we have to support \ too
#[cfg(not(windows))]
fn test_du_complex_exclude_patterns() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("azerty/xcwww/azeaze");
    at.mkdir_all("azerty/xcwww/qzerty");
    at.mkdir_all("azerty/xcwww/amazing");

    // Negation in glob should work with both ^ and !
    let result = ts
        .ucmd()
        .arg("--exclude=azerty/*/[^q]*")
        .arg("azerty")
        .succeeds();
    assert!(!result.stdout_str().contains("amazing"));
    assert!(result.stdout_str().contains("qzerty"));
    assert!(!result.stdout_str().contains("azeaze"));
    assert!(result.stdout_str().contains("xcwww"));

    let result = ts
        .ucmd()
        .arg("--exclude=azerty/*/[!q]*")
        .arg("azerty")
        .succeeds();
    assert!(!result.stdout_str().contains("amazing"));
    assert!(result.stdout_str().contains("qzerty"));
    assert!(!result.stdout_str().contains("azeaze"));
    assert!(result.stdout_str().contains("xcwww"));
}

#[test]
fn test_du_exclude_several_components() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("a/b/c");
    at.mkdir_all("a/x/y");
    at.mkdir_all("a/u/y");

    // Exact match
    let result = ts
        .ucmd()
        .arg("--exclude=a/u")
        .arg("--exclude=a/b")
        .arg("a")
        .succeeds();
    assert!(!result.stdout_str().contains("a/u"));
    assert!(!result.stdout_str().contains("a/b"));
}

#[test]
fn test_du_exclude_invalid_syntax() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("azerty/xcwww/azeaze");

    ts.ucmd()
        .arg("--exclude=a[ze")
        .arg("azerty")
        .fails()
        .stderr_contains("du: Invalid exclude syntax");
}

#[test]
fn test_du_option_values_starting_with_hyphen() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir");
    at.write("dir/-skip", "content");
    at.write("dir/keep", "content");
    at.write("-patterns", "-skip\n");
    at.write("-list", "dir/keep\0");

    ts.ucmd()
        .args(&["-a", "--exclude", "-skip", "dir"])
        .succeeds()
        .stdout_contains("keep")
        .stdout_does_not_contain("-skip");

    ts.ucmd()
        .args(&["-a", "-X", "-patterns", "dir"])
        .succeeds()
        .stdout_contains("keep")
        .stdout_does_not_contain("-skip");

    ts.ucmd()
        .args(&["--files0-from", "-list"])
        .succeeds()
        .stdout_contains("keep");
}

#[rstest]
#[case::long("--exclude-from=nonexistent-file", "nonexistent-file")]
#[case::short("-Xno such file", "'no such file'")]
fn test_du_exclude_from_nonexistent_file(#[case] arg: &str, #[case] name: &str) {
    new_ucmd!()
        .arg(arg)
        .fails_with_code(1)
        .usage_error(format!("{name}: No such file or directory"));
}

#[test]
fn test_du_exclude_from_stdin() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("d/skip");
    at.write("d/a", "x");
    at.write("d/skip/b", "y");
    ucmd.args(&["--inodes", "-X", "-", "d"])
        .pipe_in("skip\n")
        .succeeds()
        .stdout_only("2\td\n");
}

#[cfg(all(target_os = "linux", not(target_env = "musl")))]
#[test]
fn test_du_exclude_from_read_error() {
    new_ucmd!()
        .arg("--exclude-from=/proc/self/mem")
        .fails_with_code(1)
        .usage_error("/proc/self/mem: Input/output error");
}

#[cfg(not(windows))]
#[test]
fn test_du_symlink_fail() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.symlink_file("non-existing.txt", "target.txt");

    ts.ucmd().arg("-L").arg("target.txt").fails_with_code(1);
}

#[cfg(all(unix, not(target_os = "openbsd")))]
#[uutests::wasi_ignore(NoBlockSizeSupport)]
#[test]
fn test_du_symlink_multiple_fail() {
    use std::os::unix::fs::MetadataExt;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.symlink_file("non-existing.txt", "target.txt");
    at.write("file1", "azeaze");

    let result = ts.ucmd().arg("-L").arg("target.txt").arg("file1").fails();
    assert_eq!(result.code(), 1);
    let kib = at.metadata("file1").blocks().div_ceil(2);
    result.stdout_is(format!("{kib}\tfile1\n"));
}

#[test]
// Disable on Windows because of different path separators and handling of null characters
#[cfg(not(windows))]
fn test_du_files0_from() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("testfile1", "content1");
    at.write("testfile2", "content2");

    at.mkdir("testdir");
    at.write("testdir/testfile3", "content3");

    at.write("filelist", "testfile1\0testfile2\0testdir\0");

    ts.ucmd()
        .arg("--files0-from=filelist")
        .succeeds()
        .stdout_contains("testfile1")
        .stdout_contains("testfile2")
        .stdout_contains("testdir");
}

#[test]
fn test_du_files0_from_ignore_duplicate_file_names() {
    // The same file listed twice is counted once via inode tracking.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file = "testfile";

    at.touch(file);
    at.write("filelist", &format!("{file}\0{file}\0"));

    ts.ucmd()
        .arg("--files0-from=filelist")
        .succeeds()
        .stdout_is(format!("0\t{file}\n"));
}

#[test]
fn test_du_files0_from_duplicate_file_names_with_count_links() {
    // With -l the inode dedup is disabled, so a repeated name is listed each time.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file = "testfile";

    at.touch(file);
    at.write("filelist", &format!("{file}\0{file}\0"));

    ts.ucmd()
        .arg("-l")
        .arg("--files0-from=filelist")
        .succeeds()
        .stdout_is(format!("0\t{file}\n0\t{file}\n"));
}

#[test]
fn test_du_files0_from_missing_file_listed_twice() {
    // A missing file listed twice must be reported each time, not deduplicated.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("filelist", "missing\0missing\0");

    ts.ucmd()
        .arg("--files0-from=filelist")
        .fails_with_code(1)
        .stderr_only(
            "du: cannot access 'missing': No such file or directory\n\
             du: cannot access 'missing': No such file or directory\n",
        );
}

#[test]
fn test_du_files0_from_with_invalid_zero_length_file_names() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.touch("testfile");

    at.write("filelist", "\0testfile\0\0");

    ts.ucmd()
        .arg("--files0-from=filelist")
        .fails_with_code(1)
        .stdout_contains("testfile")
        .stderr_contains("filelist:1: invalid zero-length file name")
        .stderr_contains("filelist:3: invalid zero-length file name");
}

#[test]
fn test_du_files0_from_stdin() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("testfile1", "content1");
    at.write("testfile2", "content2");

    let input = "testfile1\0testfile2\0";

    ts.ucmd()
        .arg("--files0-from=-")
        .pipe_in(input)
        .succeeds()
        .stdout_contains("testfile1")
        .stdout_contains("testfile2");
}

#[test]
fn test_du_files0_from_stdin_ignore_duplicate_file_names() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file = "testfile";

    at.touch(file);

    let input = format!("{file}\0{file}");

    ts.ucmd()
        .arg("--files0-from=-")
        .pipe_in(input)
        .succeeds()
        .stdout_is(format!("0\t{file}\n"));
}

#[test]
fn test_du_files0_from_stdin_with_invalid_zero_length_file_names() {
    new_ucmd!()
        .arg("--files0-from=-")
        .pipe_in("\0\0")
        .fails_with_code(1)
        .stderr_contains("-:1: invalid zero-length file name")
        .stderr_contains("-:2: invalid zero-length file name");
}

#[test]
fn test_du_files0_from_stdin_with_stdin_as_input() {
    new_ucmd!()
        .arg("--files0-from=-")
        .pipe_in("-")
        .fails_with_code(1)
        .stderr_is(
            "du: when reading file names from standard input, no file name of '-' allowed\n",
        );
}

#[test]
fn test_du_files0_from_dir() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir");

    let result = ts.ucmd().arg("--files0-from=dir").fails();
    assert_eq!(result.stderr_str(), "du: dir: read error: Is a directory\n");
}

#[rstest]
#[case::stdin("--files0-from=-")]
#[case::file("--files0-from=filelist")]
fn test_du_files0_from_combined(#[case] files0_from: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("filelist", "dir\0");

    ucmd.args(&[files0_from, "foo"])
        .fails_with_code(1)
        .stderr_is(
            "du: extra operand 'foo'\nfile operands cannot be combined with --files0-from\n",
        );
}

#[test]
fn test_invalid_time_style() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .arg("-s")
        .arg("--time-style=banana")
        .succeeds()
        .stdout_does_not_contain("du: invalid argument 'banana' for 'time style'");
}

#[test]
fn test_human_size() {
    use std::fs::File;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = at.plus_as_string("d");
    at.mkdir(&dir);

    for i in 1..=1023 {
        let file_path = format!("{dir}/file{i}");
        File::create(&file_path).expect("Failed to create file");
    }

    ts.ucmd()
        .arg("--inodes")
        .arg("-h")
        .arg(&dir)
        .succeeds()
        .stdout_contains(format!("1.0K	{dir}"));
}

#[cfg(not(target_os = "android"))]
#[test]
fn test_du_deduplicated_input_args() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("d");
    at.mkdir("d/d");
    at.touch("d/f");
    at.hard_link("d/f", "d/h");

    let result = ts
        .ucmd()
        .arg("--inodes")
        .arg("d")
        .arg("d")
        .arg("d")
        .succeeds();
    result.no_stderr();

    let result_seq: Vec<String> = result
        .stdout_str()
        .lines()
        .map(|x| x.parse().unwrap())
        .collect();
    #[cfg(windows)]
    assert_eq!(result_seq, ["1\td\\d", "3\td"]);
    #[cfg(not(windows))]
    assert_eq!(result_seq, ["1\td/d", "3\td"]);
}

#[cfg(not(target_os = "android"))]
#[test]
fn test_du_no_deduplicated_input_args() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("d");
    at.touch("d/d");

    let result = ts
        .ucmd()
        .arg("--inodes")
        .arg("-l")
        .arg("d")
        .arg("d")
        .arg("d")
        .succeeds();
    result.no_stderr();

    let result_seq: Vec<String> = result
        .stdout_str()
        .lines()
        .map(|x| x.parse().unwrap())
        .collect();
    assert_eq!(result_seq, ["2\td", "2\td", "2\td"]);
}

#[test]
fn test_du_blocksize_zero_do_not_panic() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("foo", "some content");
    for block_size in ["0", "00", "000", "0x0", "0b0"] {
        ts.ucmd()
            .arg(format!("-B{block_size}"))
            .arg("foo")
            .fails()
            .stderr_only(format!(
                "du: invalid --block-size argument '{block_size}'\n"
            ));
    }
}

#[test]
fn test_du_inodes_blocksize_ineffective() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let fpath = at.plus("test.txt");
    at.touch(fpath);
    for method in ["-B3", "--block-size=3", "-BM"] {
        // No warning
        ts.ucmd()
            .arg(method)
            .arg("--inodes")
            .arg("test.txt")
            .succeeds()
            .stdout_only("1\ttest.txt\n");
    }
    for method in ["--apparent-size", "-b"] {
        // A warning appears!
        ts.ucmd()
            .arg(method)
            .arg("--inodes")
            .arg("test.txt")
            .succeeds()
            .stdout_is("1\ttest.txt\n")
            .stderr_is(
                "du: warning: options --apparent-size and -b are ineffective with --inodes\n",
            );
    }
}

#[test]
fn test_du_inodes_total_text() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("d/d");

    let result = ts.ucmd().arg("--inodes").arg("-c").arg("d").succeeds();

    let lines: Vec<&str> = result.stdout_str().lines().collect();

    assert_eq!(lines.len(), 3);

    let total_line = lines.last().unwrap();
    assert!(total_line.contains("total"));

    let parts: Vec<&str> = total_line.split('\t').collect();
    assert_eq!(parts.len(), 2);

    assert!(parts[0].parse::<u64>().is_ok());
}

#[test]
fn test_du_threshold_no_suggested_values() {
    // tested by tests/du/threshold
    let ts = TestScenario::new(util_name!());

    let result = ts.ucmd().arg("--threshold").fails();
    assert!(!result.stderr_str().contains("[possible values: ]"));
}

#[test]
#[cfg(target_os = "linux")]
fn test_du_long_path_safe_traversal() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let mut deep_path = String::from("long_path_test");
    at.mkdir(&deep_path);

    for i in 0..15 {
        let long_dir_name = format!("{}{i}", "a".repeat(100));
        deep_path = format!("{deep_path}/{long_dir_name}");
        at.mkdir_all(&deep_path);
    }

    let test_file = format!("{deep_path}/test.txt");
    at.write(&test_file, "test content");

    let result = ts.ucmd().arg("-s").arg("long_path_test").succeeds();
    assert!(result.stdout_str().contains("long_path_test"));

    let result = ts.ucmd().arg("long_path_test").succeeds();
    let lines: Vec<&str> = result.stdout_str().trim().lines().collect();
    assert!(lines.len() >= 15);
}
#[test]
#[cfg(unix)]
fn test_du_very_deep_directory() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let mut current_path = String::from("x");
    at.mkdir(&current_path);

    for _ in 0..10 {
        current_path = format!("{current_path}/x");
        at.mkdir_all(&current_path);
    }

    at.write(format!("{current_path}/file.txt"), "deep file");

    let result = ts.ucmd().arg("-s").arg("x").succeeds();
    assert!(result.stdout_str().contains('x'));

    let result = ts.ucmd().arg("-a").arg("x").succeeds();
    let output = result.stdout_str();
    assert!(output.contains("file.txt"));
}
#[test]
#[cfg(unix)]
fn test_du_safe_traversal_with_symlinks() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let mut deep_path = String::from("symlink_test");
    at.mkdir(&deep_path);

    for i in 0..8 {
        let dir_name = format!("{}{i}", "b".repeat(50));
        deep_path = format!("{deep_path}/{dir_name}");
        at.mkdir_all(&deep_path);
    }

    at.write(format!("{deep_path}/target.txt"), "target content");

    at.symlink_file(format!("{deep_path}/target.txt"), "shallow_link.txt");

    let result = ts.ucmd().arg("-L").arg("shallow_link.txt").succeeds();
    assert!(!result.stdout_str().is_empty());

    let result = ts.ucmd().arg("shallow_link.txt").succeeds();
    assert!(!result.stdout_str().is_empty());
}
#[test]
#[cfg(unix)]
fn test_du_inaccessible_directory() {
    // tested by tests/du/no-x
    let ts = TestScenario::new(util_name!());
    let at = ts.fixtures.clone();

    at.mkdir("d");
    at.mkdir("d/no-x");
    at.mkdir("d/no-x/y");

    at.set_mode("d/no-x", 0o600);

    let result = ts.ucmd().arg("d").fails();
    result.stderr_contains("du: cannot access 'd/no-x/y': Permission denied");
}

/// Runs `du` while `strace` makes `syscalls` on `name` fail with `error`, as if that
/// entry had just vanished (or become inaccessible) during the walk.
/// Returns `None` (after saying so) if `strace` cannot inject errors on this machine.
#[cfg(target_os = "linux")]
fn run_du_with_injected_error(
    du_args: &[&str],
    syscalls: &str,
    name: &str,
    error: &str,
) -> Option<std::process::Output> {
    use std::process::Command;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let bin = ts.bin_path.to_string_lossy().into_owned();

    at.mkdir("tree");
    for file in ["a.txt", "b.txt", "gone.txt"] {
        at.touch(format!("tree/{file}"));
    }
    at.mkdir("tree/gone_dir");

    // strace's -P compares the given path with the one the syscall receives, as is:
    // the safe walker passes the bare name, the -L walker adds `./`.
    // One expression: separate `-e inject=` options for the same syscalls override
    // each other instead of combining.
    let inject = format!("inject={syscalls}:error={error}");
    let Ok(output) = Command::new("strace")
        .current_dir(at.plus("tree"))
        .env("LC_ALL", "C")
        .args([
            "-f",
            "-qq",
            "-o",
            "/dev/null",
            "-P",
            name,
            "-P",
            &format!("./{name}"),
            "-e",
            &inject,
        ])
        .arg(&bin)
        .arg("du")
        .args(du_args)
        .arg(".")
        .output()
    else {
        eprintln!("TEST SKIPPED: strace is not available");
        return None;
    };

    if String::from_utf8_lossy(&output.stderr).contains("ptrace") {
        eprintln!("TEST SKIPPED: strace is not allowed to trace");
        return None;
    }
    Some(output)
}

/// An entry that disappears while `du` walks a directory is skipped silently,
/// as GNU du does (issue #16644). Covers both walkers: the safe, fd-based one
/// (plain `-a`) and the path-based one used with `-L`.
#[cfg(target_os = "linux")]
#[rstest]
#[case::safe_walker(&["-a"], "newfstatat,statx", "gone.txt")]
#[case::dereference_walker(&["-L", "-a"], "newfstatat,statx", "gone.txt")]
#[case::safe_walker_open_dir(&["-a"], "?open,openat", "gone_dir")]
#[case::dereference_walker_open_dir(&["-L", "-a"], "?open,openat", "gone_dir")]
fn test_du_skips_entry_removed_during_walk(
    #[case] args: &[&str],
    #[case] syscalls: &str,
    #[case] name: &str,
) {
    let Some(output) = run_du_with_injected_error(args, syscalls, name, "ENOENT") else {
        return;
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(!stderr.contains("cannot"), "{stderr}");
    assert!(!stdout.contains(name), "{stdout}");
}

/// Only a vanished entry is skipped: other errors during the walk are still reported.
#[cfg(target_os = "linux")]
#[test]
fn test_du_dereference_still_reports_other_errors_during_walk() {
    let Some(output) =
        run_du_with_injected_error(&["-L", "-a"], "newfstatat,statx", "gone.txt", "EACCES")
    else {
        return;
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("cannot access"), "{stderr}");
    assert!(stderr.contains("Permission denied"), "{stderr}");
}

/// With `-L`, a dangling symlink found during the walk is still reported:
/// `NotFound` alone does not mean the entry vanished.
#[cfg(unix)]
#[test]
fn test_du_dereference_still_reports_dangling_symlink_during_walk() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir");
    at.touch("dir/file");
    at.symlink_file("missing", "dir/dangling");

    ts.ucmd()
        .args(&["-L", "-a", "dir"])
        .fails_with_code(1)
        .stderr_contains("cannot access 'dir/dangling': No such file or directory");
}

#[test]
#[cfg(unix)]
fn test_du_symlink_self_reference() {
    // Test symlink that points to its own directory
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("selfref");
    at.symlink_dir("selfref", "selfref/self");

    let result = ts.ucmd().arg("-L").arg("selfref").succeeds();

    result.stdout_contains("selfref");
    // Should not show the self-referencing symlink to avoid infinite recursion
    result.stdout_does_not_contain("selfref/self");
}

#[test]
#[cfg(unix)]
fn test_du_long_symlink_chain() {
    // Test that very long symlink chains are handled gracefully
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Create a simple structure that tests symlink depth limits
    // Instead of trying to create a chain that causes ELOOP, test that reasonable chains work
    at.mkdir_all("deep/level1/level2/level3/level4/level5");
    at.write(
        "deep/level1/level2/level3/level4/level5/file.txt",
        "content",
    );

    at.symlink_dir("deep/level1", "link1");
    at.symlink_dir("link1/level2", "link2");
    at.symlink_dir("link2/level3", "link3");

    let result = ts.ucmd().arg("-L").arg("link3").succeeds();
    result.stdout_contains("link3");
}

#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_du_bind_mount_simulation() {
    // Simulate bind mount scenario using hard links where possible
    // Note: This test simulates what bind mounts do - making the same directory
    // appear in multiple places with the same inode
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("mount_test/subdir");
    at.write("mount_test/file1.txt", "content1");
    at.write("mount_test/subdir/file2.txt", "content2");

    // On systems where we can't create actual bind mounts,
    // we test that cycle detection works with symlinks that would create similar cycles
    at.symlink_dir("../mount_test", "mount_test/subdir/cycle_link");

    let result = ts.ucmd().arg("mount_test").succeeds();

    result.stdout_contains("mount_test/subdir");
    result.stdout_contains("mount_test");

    result.stdout_does_not_contain("mount_test/subdir/cycle_link");
}

#[test]
#[cfg(unix)]
fn test_du_symlink_depth_tracking() {
    // Test that du can handle reasonable symlink chains without hitting depth limits
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir_all("chain/dir1/dir2/dir3");
    at.write("chain/dir1/dir2/dir3/file.txt", "content");

    at.symlink_dir("chain/dir1/dir2", "shortcut");

    let result = ts.ucmd().arg("-L").arg("shortcut").succeeds();
    result.stdout_contains("shortcut/dir3");
    result.stdout_contains("shortcut");
}

#[test]
#[cfg(target_os = "linux")]
fn test_du_long_path_from_unreadable() {
    // Test du behavior with unreadable directories
    // This verifies that du can handle very long paths when the current directory is unreadable
    use std::env;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Create a deep hierarchy
    // Use a more reasonable depth for unit tests
    let dir_name = "x".repeat(200);
    let mut current_path = String::new();

    for i in 0..20 {
        if i == 0 {
            current_path = dir_name.clone();
        } else {
            current_path = format!("{current_path}/{dir_name}");
        }
        at.mkdir_all(&current_path);
    }

    at.write(format!("{current_path}/test.txt"), "test content");

    at.mkdir("inaccessible");

    let original_cwd = env::current_dir().unwrap();

    let inaccessible_path = at.plus("inaccessible");
    env::set_current_dir(&inaccessible_path).unwrap();

    // Remove read permission from the directory
    let mut perms = fs::metadata(&inaccessible_path).unwrap().permissions();
    perms.set_mode(0o000);
    fs::set_permissions(&inaccessible_path, perms).unwrap();

    // Try to run du on the long path from the unreadable directory
    let target_path = at.plus(&dir_name);
    let result = ts.ucmd().arg("-s").arg(&target_path).succeeds(); // Should succeed with safe traversal

    assert!(!result.stdout_str().is_empty());
    let output = result.stdout_str().trim();
    let parts: Vec<&str> = output.split_whitespace().collect();
    assert_eq!(parts.len(), 2);

    assert!(parts[0].parse::<u64>().is_ok());
    assert!(parts[1].contains(&dir_name[..50])); // Check first part of the long name

    env::set_current_dir(&original_cwd).unwrap();

    // Restore permissions so the directory can be cleaned up
    let mut perms = fs::metadata(&inaccessible_path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&inaccessible_path, perms).unwrap();
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_du_hard_links_multiple_dirs_in_args() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir1");
    at.mkdir("dir2");
    at.write("dir1/file", "hello world");
    at.hard_link("dir1/file", "dir2/link");

    let result = ts.ucmd().args(&["dir1", "dir2"]).succeeds();
    let lines: Vec<&str> = result.stdout_str().lines().collect();
    let size = |i: usize| lines[i].split_once('\t').unwrap().0.parse::<u64>().unwrap();
    assert!(size(0) > size(1));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_du_hard_links_multiple_links_in_args() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir1");
    at.write("dir1/file", "hello world");
    at.hard_link("dir1/file", "dir1/link");

    let result = ts.ucmd().args(&["dir1/file", "dir1/link"]).succeeds();
    result.stdout_contains("dir1/file");
    result.stdout_does_not_contain("dir1/link");

    let result = ts.ucmd().args(&["-L", "dir1/file", "dir1/link"]).succeeds();
    result.stdout_contains("dir1/file");
    result.stdout_does_not_contain("dir1/link");
}

#[test]
#[cfg(unix)]
fn test_du_symlinks_multiple_links_in_args() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir1");
    at.write("dir1/file", "hello world");
    at.symlink_file("dir1/file", "dir1/link");

    let result = ts.ucmd().args(&["dir1/file", "dir1/link"]).succeeds();
    result.stdout_contains("dir1/file");
    result.stdout_contains("dir1/link");

    let result = ts.ucmd().args(&["-L", "dir1/file", "dir1/link"]).succeeds();
    result.stdout_contains("dir1/file");
    result.stdout_does_not_contain("dir1/link");
}

#[test]
fn test_block_size_args_override() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "override_args_dir";
    let nested_dir = "override_args_dir/nested_dir";
    let nested_dir_2 = "override_args_dir/nested_dir_2";

    at.mkdir_all(nested_dir);
    at.mkdir_all(nested_dir_2);
    let fpath = at.plus(format!("{nested_dir}/file"));
    std::fs::File::create(fpath)
        .expect("cannot create test file")
        .set_len(100_000_000)
        .expect("cannot set file size");

    let fpath2 = at.plus(format!("{nested_dir}/file_2"));
    std::fs::File::create(fpath2)
        .expect("cannot create test file")
        .set_len(100_000_000)
        .expect("cannot set file size");

    let fpath = at.plus(format!("{nested_dir_2}/file_3"));
    std::fs::File::create(fpath)
        .expect("cannot create test file")
        .set_len(100_000)
        .expect("cannot set file size");

    let fpath2 = at.plus(format!("{nested_dir_2}/file_4"));
    std::fs::File::create(fpath2)
        .expect("cannot create test file")
        .set_len(100)
        .expect("cannot set file size");

    let test_cases = [
        (["-sk", "-m"], vec!["-sm"]),
        (["-sk", "-b"], vec!["-sb"]),
        (["-sm", "-k"], vec!["-sk"]),
        (["-sk", "--si"], vec!["-s", "--si"]),
        (["-sk", "-h"], vec!["-s", "-h"]),
        (["-sm", "--block-size=128"], vec!["-s", "--block-size=128"]),
        (["--block-size=128", "-b"], vec!["-b"]),
        (["--si", "-b"], vec!["-b"]),
        (["-h", "-b"], vec!["-b"]),
    ];

    for (idx, (overwriting_args, expected)) in test_cases.into_iter().enumerate() {
        let overridden_args = ts
            .ucmd()
            .arg(dir)
            .args(&overwriting_args)
            .succeeds()
            .stdout_move_str();

        let single_args = ts
            .ucmd()
            .arg(dir)
            .args(&expected)
            .succeeds()
            .stdout_move_str();

        assert_eq!(
            overridden_args, single_args,
            "The last argument of m, k and b should overwrite. Run: {idx}"
        );
    }
}

#[test]
fn test_block_override_b_still_has_apparent_size() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "override_args_dir";
    let nested_dir = "override_args_dir/nested_dir";

    at.mkdir_all(nested_dir);
    let fpath = at.plus(format!("{nested_dir}/file"));
    std::fs::File::create(fpath)
        .expect("cannot create test file")
        .set_len(100_000_000)
        .expect("cannot set file size");

    let fpath2 = at.plus(format!("{nested_dir}/file_2"));
    std::fs::File::create(fpath2)
        .expect("cannot create test file")
        .set_len(100_000_000)
        .expect("cannot set file size");

    let test_cases = [
        (["-b", "-m"], ["-m", "--apparent-size"]),
        (["-b", "-k"], ["-k", "--apparent-size"]),
        (["-b", "--si"], ["--si", "--apparent-size"]),
        (["-b", "-h"], ["-h", "--apparent-size"]),
        (
            ["-b", "--block-size=128"],
            ["--block-size=128", "--apparent-size"],
        ),
    ];

    for (idx, (overwriting_args, expected)) in test_cases.into_iter().enumerate() {
        let overridden_args = ts
            .ucmd()
            .arg(dir)
            .args(&overwriting_args)
            .succeeds()
            .stdout_move_str();

        let single_args = ts
            .ucmd()
            .arg(dir)
            .args(&expected)
            .succeeds()
            .stdout_move_str();

        assert_eq!(
            overridden_args, single_args,
            "Overwriting the b flag should still leave --apparent-size active. Run: {idx}"
        );
    }
}

#[test]
fn test_overriding_block_size_arg_with_invalid_value_still_errors() {
    new_ucmd!()
        .args(&["--block-size=abc", "-m"])
        .fails_with_code(1)
        .stderr_contains("invalid --block-size argument 'abc'");
    new_ucmd!()
        .args(&["--block-size=abc", "-k"])
        .fails_with_code(1)
        .stderr_contains("invalid --block-size argument 'abc'");
    new_ucmd!()
        .args(&["--block-size=abc", "-b"])
        .fails_with_code(1)
        .stderr_contains("invalid --block-size argument 'abc'");
    new_ucmd!()
        .args(&["--block-size=abc", "-h"])
        .fails_with_code(1)
        .stderr_contains("invalid --block-size argument 'abc'");
    new_ucmd!()
        .args(&["--block-size=abc", "--si"])
        .fails_with_code(1)
        .stderr_contains("invalid --block-size argument 'abc'");
}

#[test]
fn test_du_repeated_h() {
    new_ucmd!().args(&["-s", "-h", "-h"]).succeeds();
}

#[test]
fn test_du_repeated_a() {
    new_ucmd!().args(&["-a", "-a"]).succeeds();
}

#[test]
fn test_du_repeated_apparent_size() {
    new_ucmd!()
        .args(&["-s", "-A", "-A"])
        .succeeds()
        .stdout_only("6\t.\n");
}

#[test]
fn test_du_repeated_block_size() {
    new_ucmd!()
        .args(&["-s", "-B", "100", "-B", "100"])
        .succeeds();
}

#[test]
fn test_du_repeated_b() {
    new_ucmd!()
        .args(&["-s", "-b", "-b"])
        .succeeds()
        .stdout_only("5148\t.\n");
}

#[test]
fn test_du_repeated_c() {
    new_ucmd!().args(&["-s", "-c", "-c"]).succeeds();
}

#[test]
fn test_du_repeated_d() {
    new_ucmd!().args(&["-d", "2", "-d", "2"]).succeeds();
}

#[test]
fn test_du_repeated_inodes() {
    new_ucmd!()
        .args(&["-s", "--inodes", "--inodes"])
        .succeeds()
        .stdout_only("11\t.\n");
}

#[test]
fn test_du_repeated_k() {
    new_ucmd!().args(&["-s", "-k", "-k"]).succeeds();
}

#[test]
fn test_du_repeated_l() {
    new_ucmd!().args(&["-s", "-l", "-l"]).succeeds();
}

#[test]
fn test_du_repeated_dereference() {
    new_ucmd!().args(&["-s", "-L", "-L"]).succeeds();
}

#[test]
fn test_du_repeated_dereference_args() {
    new_ucmd!().args(&["-s", "-D", "-D"]).succeeds();
}

#[test]
fn test_du_repeated_no_dereference() {
    new_ucmd!().args(&["-s", "-P", "-P"]).succeeds();
}

#[test]
fn test_du_repeated_m() {
    new_ucmd!()
        .args(&["-s", "-m", "-m"])
        .succeeds()
        .stdout_only("1\t.\n");
}

#[test]
fn test_du_repeated_0() {
    new_ucmd!().args(&["-s", "-0", "-0"]).succeeds();
}

#[test]
fn test_du_repeated_separate_dirs() {
    new_ucmd!().args(&["-s", "-S", "-S"]).succeeds();
}

#[test]
fn test_du_repeated_s() {
    new_ucmd!().args(&["-s", "-s"]).succeeds();
}

#[test]
fn test_du_repeated_si() {
    new_ucmd!().args(&["-s", "--si", "--si"]).succeeds();
}

#[test]
fn test_du_repeated_x() {
    new_ucmd!().args(&["-s", "-x", "-x"]).succeeds();
}

#[test]
fn test_du_repeated_t() {
    new_ucmd!()
        .args(&["-s", "-t", "100", "-t", "100"])
        .succeeds();
}

#[test]
fn test_du_negative_max_depth_is_rejected() {
    // A negative depth must reach du's own parser instead of being taken for
    // an option by the argument parser.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("deep");
    at.mkdir("deep/deeper");

    for depth in ["-7", "-1"] {
        ts.ucmd()
            .args(&["-d", depth, "deep"])
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains(format!("du: invalid maximum depth '{depth}'"));
    }

    ts.ucmd()
        .args(&["--max-depth=-3", "deep"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("du: invalid maximum depth '-3'");
}

#[test]
fn test_du_max_depth_takes_a_c_integer() {
    // GNU du reads the depth like a C integer: leading blanks, a sign, and a
    // base from the prefix (0x hex, 0b binary, 0 octal).
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir_all("d/1/2/3/4/5/6/7/8/9");

    for (depth, lines) in [
        ("010", 9),
        ("012", 10),
        ("0x3", 4),
        ("0XA", 10),
        ("0b11", 4),
        (" \t3", 4),
        ("+0x2", 3),
        ("-0", 1),
        ("0", 1),
        ("077777777777777777777", 10),
    ] {
        let result = ts.ucmd().args(&["-d", depth, "d"]).succeeds();
        result.no_stderr();
        let out = result.stdout_str();
        assert_eq!(out.lines().count(), lines, "-d {depth:?}: {out}");
    }

    for depth in [
        "08",
        "0x",
        "0b",
        "0b2",
        "3 ",
        "+ 3",
        "-0x1",
        "9223372036854775808",
    ] {
        ts.ucmd()
            .args(&["-d", depth, "d"])
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains(format!("du: invalid maximum depth '{depth}'"));
    }
}

#[test]
fn test_du_summarize_with_max_depth() {
    use uucore::display::Quotable;
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("deep");
    at.mkdir("deep/deeper");

    // A depth of 0 is what -s means anyway: GNU only warns.
    for args in [&["-s", "--max-depth=0"][..], &["-d", "0", "-s"][..]] {
        ts.ucmd()
            .args(args)
            .arg("deep")
            .succeeds()
            .stdout_contains("deep")
            .stdout_does_not_contain("deeper")
            .stderr_is("du: warning: summarizing is the same as using --max-depth=0\n");
    }

    // Any other depth conflicts with -s.
    ts.ucmd()
        .args(&["-s", "--max-depth=1", "deep"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(format!(
            "du: summarizing conflicts with --max-depth={}\n",
            "1".maybe_quote()
        ));

    // An invalid depth is reported as such, -s or not.
    ts.ucmd()
        .args(&["-s", "--max-depth=abc", "deep"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("du: invalid maximum depth 'abc'");
}

#[test]
fn test_du_repeated_v() {
    new_ucmd!().args(&["-s", "-v", "-v"]).succeeds();
}

#[test]
fn test_du_repeated_files0_from() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Set up the data for use with command 'du' and argument '--files0-from'.
    // File 'somefile' has to contain a list of NUL-terminated directory and
    // file names.
    at.mkdir("dir");
    at.write("dir/file2", "xyz");
    at.write("./somefile", "dir\0");

    ts.ucmd()
        .args(&[
            "-s",
            "--files0-from",
            "somefile",
            "--files0-from",
            "somefile",
        ])
        .succeeds();
}

#[test]
#[cfg(feature = "touch")]
fn test_du_repeated_time() {
    let ts = TestScenario::new(util_name!());

    // du --time formats the timestamp according to the local timezone. We set the TZ
    // environment variable to UTC in the commands below to ensure consistent outputs
    // and test results regardless of the timezone of the machine this test runs in.

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-a")
        .arg("-t")
        .arg("201505150000")
        .arg("date_test")
        .succeeds();

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("201606160000")
        .arg("date_test")
        .succeeds();

    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("date_test")
        .arg("--time")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16 00:00\tdate_test\n");
}

#[test]
#[cfg(feature = "touch")]
fn test_du_repeated_time_style() {
    let ts = TestScenario::new(util_name!());

    // du --time formats the timestamp according to the local timezone. We set the TZ
    // environment variable to UTC in the commands below to ensure consistent outputs
    // and test results regardless of the timezone of the machine this test runs in.

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-a")
        .arg("-t")
        .arg("201505150000")
        .arg("date_test")
        .succeeds();

    ts.ccmd("touch")
        .env("TZ", "UTC")
        .arg("-m")
        .arg("-t")
        .arg("201606160000")
        .arg("date_test")
        .succeeds();

    // full-iso
    let result = ts
        .ucmd()
        .env("TZ", "UTC")
        .arg("--time")
        .arg("--time-style=full-iso")
        .arg("--time-style=full-iso")
        .arg("date_test")
        .succeeds();
    result.stdout_only("0\t2016-06-16 00:00:00.000000000 +0000\tdate_test\n");
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_unknown_unit_of_block_size() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-B", "1fb"])
            .fails_with_code(1);

        // The number parsed; only the unit did not.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
du: invalid suffix in --block-size argument '1fb'
   ╭─[ du:1:8 ]
   │
 1 │ du -B 1fb
   │        ─┬
   │         ╰── not a known unit
   │
   │ Help: a size is a number and an optional unit: K, M, G and so on for 1024, KB, MB, GB for 1000
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_inside_an_attached_block_size() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .arg("--block-size=1fb")
            .fails_with_code(1);

        assert_eq!(result.caret_column(), Some(18));
        assert!(
            result.stderr_as_displayed().contains("not a known unit"),
            "{}",
            result.stderr_as_displayed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_skips_the_grouping_quote_of_a_block_size() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .arg("--block-size='7zb")
            .fails_with_code(1);

        // `du --block-size='7` puts the unit at column 19.
        assert_eq!(result.caret_column(), Some(19));
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_a_zero_block_size() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-B", "0"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // Zero parses as a number but is not a usable block size, so the
        // whole value is underlined and nothing is said about the unit.
        assert!(
            stderr.starts_with("du: invalid --block-size argument '0'"),
            "{stderr}"
        );
        assert_eq!(result.caret_column(), Some(7));
        assert!(!stderr.contains("not a known unit"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_the_sign_of_a_rejected_threshold() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-t", "-0"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // '-0' is rejected for the sign and the zero together, so the caret
        // covers both.
        assert!(
            stderr.starts_with("du: invalid --threshold argument '-0'"),
            "{stderr}"
        );
        assert_eq!(result.caret_column(), Some(7));
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_skips_the_sign_of_a_threshold_with_an_unknown_unit() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-t", "-1fb"])
            .fails_with_code(1);

        // Here only the unit is at fault, so the sign is not underlined.
        assert_eq!(result.caret_column(), Some(9));
        assert!(
            result.stderr_as_displayed().contains("not a known unit"),
            "{}",
            result.stderr_as_displayed()
        );
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["-B", "1fb"])
            .fails_with_code(1)
            .stderr_is("du: invalid suffix in --block-size argument '1fb'\n");
    }
}

#[cfg(unix)]
#[test]
fn test_last_of_dereference_args_no_dereference_wins() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.symlink_file("missing", "dangling");
    // -P last wins: the dangling symlink argument is not dereferenced, so du succeeds.
    scene
        .ucmd()
        .args(&["--dereference-args", "-P", "dangling"])
        .succeeds()
        .stdout_contains("dangling");
    // --dereference-args last wins: dereferencing the dangling argument fails.
    scene
        .ucmd()
        .args(&["-P", "--dereference-args", "dangling"])
        .fails()
        .stderr_contains("cannot access 'dangling'");
}

#[cfg(not(windows))]
#[test]
fn test_dereference_args_after_dereference_wins() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.mkdir("outside");
    at.write("outside/file", "x");
    at.symlink_dir("outside", "dir/link");

    // `--dereference-args` last wins over `-L`: only command-line arguments
    // are dereferenced, so the symlink inside `dir` is not followed.
    scene
        .ucmd()
        .args(&["-L", "--dereference-args", "dir"])
        .succeeds()
        .stdout_does_not_contain("dir/link");

    // `-L` last wins: the symlink inside `dir` is followed and reported.
    scene
        .ucmd()
        .args(&["--dereference-args", "-L", "dir"])
        .succeeds()
        .stdout_contains("dir/link");
}

#[cfg(feature = "json")]
#[rstest::rstest]
#[case::apparent_size(&["-b"], &["-b"])]
#[case::kilobytes_are_bytes(&["-k"], &["-B1"])]
#[case::inodes(&["--inodes"], &["--inodes"])]
#[case::grand_total(&["-b", "-c"], &["-b", "-c"])]
fn test_du_json(#[case] json_args: &[&str], #[case] text_args: &[&str]) {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.mkdir_all("top/inner");
    scene.fixtures.write("top/inner/data", &"z".repeat(5000));
    scene.fixtures.write("top/note", "hello");

    // The lines of the text output, in the same order, with the size in bytes
    // (or inodes) whatever unit the text would use.
    let text = scene
        .ucmd()
        .args(&["-a", "top"])
        .args(text_args)
        .succeeds()
        .stdout_move_str();
    let expected: Vec<serde_json::Value> = text
        .lines()
        .map(|line| {
            let (size, name) = line.split_once('\t').unwrap();
            serde_json::json!({"size": size.parse::<u64>().unwrap(), "name": name})
        })
        .collect();
    let result = scene
        .ucmd()
        .args(&["--output-format=json", "-a", "top"])
        .args(json_args)
        .succeeds();
    let value: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    assert_eq!(value, serde_json::Value::from(expected));
}
