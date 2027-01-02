// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (words) asdf algo algos asha mgmt xffname hexa GFYEQ HYQK Yqxb dont checkfile unopenable ZEZTN qychcc

use rstest::rstest;
use rstest_reuse::{apply, template};

use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::TestScenario;
use uutests::util::UCommand;
use uutests::util::log_info;
use uutests::util_name;

#[template]
#[rstest]
#[case::sysv("sysv")]
#[case::bsd("bsd")]
#[case::crc("crc")]
#[case::md5("md5")]
#[case::sha1("sha1")]
#[case::sha224("sha224")]
#[case::sha256("sha256")]
#[case::sha384("sha384")]
#[case::sha512("sha512")]
#[case::blake2b("blake2b")]
#[case::blake3("blake3")]
#[case::sm3("sm3")]
fn test_all_algos(#[case] algo: &str) {}

#[template]
#[rstest]
fn test_sha(#[values("sha2", "sha3")] algo: &str, #[values(224, 256, 384, 512)] len: u32) {}

fn sha_fixture_name(algo: &str, len: u32, prefix: &str, suffix: &str) -> String {
    // assume algo is always "sha2" or "sha3"
    match algo {
        "sha2" => format!("{prefix}sha{len}{suffix}"),
        _ => format!("{prefix}sha3_{len}{suffix}"),
    }
}

#[test]
#[cfg(feature = "openssl")]
fn test_openssl_link() {
    let Ok(out) = std::process::Command::new("ldd")
        .arg(uutests::util::get_tests_binary())
        .output()
    else {
        return; // missing ldd
    };
    let dynamic = String::from_utf8_lossy(&out.stdout).contains("crypto"); // covering MSYS/MinGW too
    assert_eq!(
        std::env::var("OPENSSL_NO_VENDOR") == Ok("1".to_string()),
        dynamic,
        "unexpected linkage of static/dynamic OpenSSL. Set OPENSSL_STATIC=0 too!"
    );
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_single_file() {
    new_ucmd!()
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture("crc_single_file.expected");
}

#[test]
fn test_multiple_files() {
    new_ucmd!()
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .stdout_is_fixture("crc_multiple_files.expected");
}

#[test]
fn test_stdin() {
    new_ucmd!()
        .pipe_in_fixture("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture("crc_stdin.expected");
}

#[rstest]
#[case::crc("crc", "4294967295 0 -\n")]
#[case::bsd("bsd", "00000     0 -\n")]
#[case::sysv("sysv", "0 0 -\n")]
fn test_explicit_dash_prints_filename(#[case] algo: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(&["--algorithm", algo, "-"])
        .pipe_in(b"")
        .succeeds()
        .no_stderr()
        .stdout_is(expected);
}

#[test]
fn test_stdin_with_dash_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("-");

    ucmd.pipe_in_fixture("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture("crc_stdin.expected");
}

#[test]
fn test_empty_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("a");

    ucmd.arg("a")
        .succeeds()
        .no_stderr()
        .normalized_newlines_stdout_is("4294967295 0 a\n");
}

#[test]
fn test_arg_overrides_stdin() {
    let (at, mut ucmd) = at_and_ucmd!();
    let input = "foobarfoobar"; // spell-checker:disable-line

    at.touch("a");

    ucmd.arg("a")
        .pipe_in(input.as_bytes())
        // the command might have exited before all bytes have been pipe in.
        // in that case, we don't care about the error (broken pipe)
        .ignore_stdin_write_error()
        .succeeds()
        .no_stderr()
        .normalized_newlines_stdout_is("4294967295 0 a\n");
}

#[test]
fn test_nonexisting_file() {
    let file_name = "asdf";

    new_ucmd!()
        .arg(file_name)
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(format!("cksum: {file_name}: No such file or directory"));
}

#[test]
fn test_nonexisting_file_out() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(
        "f",
        "MD5 (nonexistent) = e5773576fc75ff0f8eba14f61587ae28\n",
    );

    ucmd.arg("-c")
        .arg("f")
        .fails()
        .stdout_contains("nonexistent: FAILED open or read")
        .stderr_contains("cksum: nonexistent: No such file or directory");
}

#[test]
fn test_one_nonexisting_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("abc.txt");
    at.touch("xyz.txt");

    ucmd.arg("abc.txt")
        .arg("asdf.txt")
        .arg("xyz.txt")
        .fails()
        .stdout_contains_line("4294967295 0 xyz.txt")
        .stderr_contains("asdf.txt: No such file or directory")
        .stdout_contains_line("4294967295 0 abc.txt");
}

// Make sure crc is correct for files larger than 32 bytes
// but <128 bytes (1 fold pclmul) // spell-checker:disable-line
#[test]
fn test_crc_for_bigger_than_32_bytes() {
    let result = new_ucmd!().arg("chars.txt").succeeds();

    let mut stdout_split = result.stdout_str().split(' ');

    let cksum: i64 = stdout_split.next().unwrap().parse().unwrap();
    let bytes_cnt: i64 = stdout_split.next().unwrap().parse().unwrap();

    assert_eq!(cksum, 586_047_089);
    assert_eq!(bytes_cnt, 16);
}

#[test]
fn test_stdin_larger_than_128_bytes() {
    let result = new_ucmd!().arg("larger_than_2056_bytes.txt").succeeds();

    let mut stdout_split = result.stdout_str().split(' ');

    let cksum: i64 = stdout_split.next().unwrap().parse().unwrap();
    let bytes_cnt: i64 = stdout_split.next().unwrap().parse().unwrap();

    assert_eq!(cksum, 945_881_979);
    assert_eq!(bytes_cnt, 2058);
}

// Windows cannot create a file with these names.
#[rstest]
#[case::crc(&[], "a\\b", "12738659 1")]
#[case::bsd(&["-a", "bsd"], "a\\b", "00120     1")]
#[case::sysv(&["-a", "sysv"], "a\\b", "120 1")]
#[case::newline(&[], "a\nb", "12738659 1")]
#[case::carriage_return(&[], "a\rb", "12738659 1")]
#[cfg(not(windows))]
fn test_legacy_output_does_not_escape_file_name(
    #[case] args: &[&str],
    #[case] name: &str,
    #[case] sum: &str,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(name, "x");

    ucmd.args(args)
        .arg(name)
        .succeeds()
        .stdout_only(format!("{sum} {name}\n"));
}

// Windows and macOS cannot create a file with this name.
#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_legacy_output_non_utf8_file_name() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    let (at, mut ucmd) = at_and_ucmd!();
    let name: OsString = OsStringExt::from_vec(b"a\xffb".to_vec());
    at.touch(&name);

    ucmd.arg(&name)
        .succeeds()
        .stdout_only_bytes(b"4294967295 0 a\xffb\n");
}

#[test]
fn test_repeated_flags() {
    new_ucmd!()
        .arg("-a")
        .arg("sha1")
        .arg("--algo=sha256")
        .arg("-a=md5")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture("md5_single_file.expected");
}

#[test]
fn test_tag_after_untagged() {
    new_ucmd!()
        .arg("--untagged")
        .arg("--tag")
        .arg("-a=md5")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture("md5_single_file.expected");
}

#[apply(test_all_algos)]
fn test_algorithm_single_file(#[case] algo: &str) {
    for option in ["-a", "--algorithm"] {
        new_ucmd!()
            .arg(format!("{option}={algo}"))
            .arg("lorem_ipsum.txt")
            .succeeds()
            .stdout_is_fixture(format!("{algo}_single_file.expected"));
    }
}

#[apply(test_all_algos)]
fn test_algorithm_multiple_files(#[case] algo: &str) {
    for option in ["-a", "--algorithm"] {
        new_ucmd!()
            .arg(format!("{option}={algo}"))
            .arg("lorem_ipsum.txt")
            .arg("alice_in_wonderland.txt")
            .succeeds()
            .stdout_is_fixture(format!("{algo}_multiple_files.expected"));
    }
}

#[apply(test_all_algos)]
fn test_algorithm_stdin(#[case] algo: &str) {
    for option in ["-a", "--algorithm"] {
        new_ucmd!()
            .arg(format!("{option}={algo}"))
            .pipe_in_fixture("lorem_ipsum.txt")
            .succeeds()
            .stdout_is_fixture(format!("{algo}_stdin.expected"));
    }
}

#[test]
fn test_untagged_single_file() {
    new_ucmd!()
        .arg("--untagged")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture("untagged/crc_single_file.expected");
}

#[test]
fn test_untagged_multiple_files() {
    new_ucmd!()
        .arg("--untagged")
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .stdout_is_fixture("untagged/crc_multiple_files.expected");
}

#[test]
fn test_untagged_stdin() {
    new_ucmd!()
        .arg("--untagged")
        .pipe_in_fixture("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture("untagged/crc_stdin.expected");
}

#[apply(test_all_algos)]
fn test_untagged_algorithm_single_file(#[case] algo: &str) {
    new_ucmd!()
        .arg("--untagged")
        .arg(format!("--algorithm={algo}"))
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture(format!("untagged/{algo}_single_file.expected"));
}

#[test]
fn test_tag_short() {
    new_ucmd!()
        .arg("-t")
        .arg("--untagged")
        .arg("--algorithm=md5")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is("cd724690f7dc61775dfac400a71f2caa  lorem_ipsum.txt\n");
}

#[test]
fn test_untagged_algorithm_after_tag() {
    new_ucmd!()
        .arg("--tag")
        .arg("--untagged")
        .arg("--algorithm=md5")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture("untagged/md5_single_file.expected");
}

#[apply(test_all_algos)]
fn test_untagged_algorithm_multiple_files(#[case] algo: &str) {
    new_ucmd!()
        .arg("--untagged")
        .arg(format!("--algorithm={algo}"))
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .stdout_is_fixture(format!("untagged/{algo}_multiple_files.expected"));
}

#[apply(test_all_algos)]
fn test_untagged_algorithm_stdin(#[case] algo: &str) {
    new_ucmd!()
        .arg("--untagged")
        .arg(format!("--algorithm={algo}"))
        .pipe_in_fixture("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture(format!("untagged/{algo}_stdin.expected"));
}

#[test]
fn test_sha_length_invalid() {
    for algo in ["sha2", "sha3"] {
        for l in ["0", "00", "13", "56", "99999999999999999999999999"] {
            new_ucmd!()
                .arg("--algorithm")
                .arg(algo)
                .arg("--length")
                .arg(l)
                .arg("/dev/null")
                .fails_with_code(1)
                .no_stdout()
                .stderr_contains(format!("invalid length: '{l}'"))
                .stderr_contains(format!(
                    "digest length for '{}' must be 224, 256, 384, or 512",
                    algo.to_ascii_uppercase()
                ));

            // Also fails with --check
            new_ucmd!()
                .arg("--algorithm")
                .arg(algo)
                .arg("--length")
                .arg(l)
                .arg("/dev/null")
                .arg("--check")
                .fails_with_code(1)
                .no_stdout()
                .stderr_contains(format!("invalid length: '{l}'"))
                .stderr_contains(format!(
                    "digest length for '{}' must be 224, 256, 384, or 512",
                    algo.to_ascii_uppercase()
                ));
        }

        // Different error for NaNs
        for l in ["512x", "x512", "512x512"] {
            new_ucmd!()
                .arg("--algorithm")
                .arg(algo)
                .arg("--length")
                .arg(l)
                .arg("/dev/null")
                .fails_with_code(1)
                .no_stdout()
                .stderr_contains(format!("invalid length: '{l}'"));

            // Also fails with --check
            new_ucmd!()
                .arg("--algorithm")
                .arg(algo)
                .arg("--length")
                .arg(l)
                .arg("/dev/null")
                .arg("--check")
                .fails_with_code(1)
                .no_stdout()
                .stderr_contains(format!("invalid length: '{l}'"));
        }
    }
}

#[test]
fn test_sha_missing_length() {
    for algo in ["sha2", "sha3"] {
        new_ucmd!()
            .arg("--algorithm")
            .arg(algo)
            .arg("lorem_ipsum.txt")
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains(format!(
                "--algorithm={algo} requires specifying --length 224, 256, 384, or 512"
            ));
    }
}

fn sha_cmd(algo: &str, len: u32) -> UCommand {
    let mut ucmd = new_ucmd!();
    ucmd.arg(format!("--algorithm={algo}"))
        .arg(format!("--length={len}"));
    ucmd
}

#[apply(test_sha)]
fn test_sha_single_file(algo: &str, len: u32) {
    sha_cmd(algo, len)
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture(sha_fixture_name(algo, len, "", "_single_file.expected"));
}

#[apply(test_sha)]
fn test_sha_multiple_files(algo: &str, len: u32) {
    sha_cmd(algo, len)
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .stdout_is_fixture(sha_fixture_name(algo, len, "", "_multiple_files.expected"));
}

#[apply(test_sha)]
fn test_sha_stdin(algo: &str, len: u32) {
    sha_cmd(algo, len)
        .pipe_in_fixture("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture(sha_fixture_name(algo, len, "", "_stdin.expected"));
}

#[apply(test_sha)]
fn test_untagged_sha_single_file(algo: &str, len: u32) {
    sha_cmd(algo, len)
        .arg("--untagged")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture(sha_fixture_name(
            algo,
            len,
            "untagged/",
            "_single_file.expected",
        ));
}

#[apply(test_sha)]
fn test_untagged_sha_multiple_files(algo: &str, len: u32) {
    sha_cmd(algo, len)
        .arg("--untagged")
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .stdout_is_fixture(sha_fixture_name(
            algo,
            len,
            "untagged/",
            "_multiple_files.expected",
        ));
}

#[apply(test_sha)]
fn test_untagged_sha_stdin(algo: &str, len: u32) {
    sha_cmd(algo, len)
        .arg("--untagged")
        .pipe_in_fixture("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture(sha_fixture_name(algo, len, "untagged/", "_stdin.expected"));
}

#[apply(test_sha)]
fn test_check_tagged_sha_single_file(algo: &str, len: u32) {
    new_ucmd!()
        .arg("--check")
        .arg(sha_fixture_name(algo, len, "", "_single_file.expected"))
        .succeeds()
        .stdout_is("lorem_ipsum.txt: OK\n");
}

#[apply(test_sha)]
fn test_check_tagged_sha_multiple_files(algo: &str, len: u32) {
    new_ucmd!()
        .arg("--check")
        .arg(sha_fixture_name(algo, len, "", "_multiple_files.expected"))
        .succeeds()
        .stdout_contains("lorem_ipsum.txt: OK\n")
        .stdout_contains("alice_in_wonderland.txt: OK\n");
}

// When checking sha2/sha3 in untagged mode, the length is automatically
// deduced from the length of the digest.
#[apply(test_sha)]
fn test_check_untagged_sha_single_file(algo: &str, len: u32) {
    new_ucmd!()
        .arg("--check")
        .arg(format!("--algorithm={algo}"))
        .arg(sha_fixture_name(
            algo,
            len,
            "untagged/",
            "_single_file.expected",
        ))
        .succeeds()
        .stdout_is("lorem_ipsum.txt: OK\n");
}

#[apply(test_sha)]
fn test_check_untagged_sha_multiple_files(algo: &str, len: u32) {
    new_ucmd!()
        .arg("--check")
        .arg(format!("--algorithm={algo}"))
        .arg(sha_fixture_name(
            algo,
            len,
            "untagged/",
            "_multiple_files.expected",
        ))
        .succeeds()
        .stdout_contains("lorem_ipsum.txt: OK\n")
        .stdout_contains("alice_in_wonderland.txt: OK\n");
}

#[rstest]
#[case::sha2("sha2", &[
    "d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f",
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b",
    "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
])]
#[case::sha3("sha3", &[
    "6b4e03423667dbb73b6e15454f0eb1abd4597f9a1b078e3f5b5a6bc7",
    "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a",
    "0c63a75b845e4f7d01107d852e4c2485c51a50aaaa94fc61995e71bbee983a2ac3713831264adb47fb6bd1e058d5f004",
    "a69f73cca23a9ac5c8b567dc185a756e97c982164fe25859e0d1dcc1475c80a615b2123af1f5f94c11e3e9402c3ac558f500199d95b6d3e301758586281dcd26"
])]
fn test_check_untagged_sha_invalid_length(#[case] algo: &str, #[case] digests: &[&str; 4]) {
    // When checking with --algorithm sha2/sha3, Guess the length from the provided
    // digest. Raise "improperly formatted" if the digest is not af adequate
    // size (224, 256, 384 or 512 bits).

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    at.touch("c");
    at.touch("d");
    at.touch("e");

    let invalid = "xxxx  e";

    ucmd.arg("-a")
        .arg(algo)
        .arg("-c")
        .pipe_in(format!(
            "{}  a\n{}  b\n{}  c\n{}  d\n{invalid}",
            digests[0], digests[1], digests[2], digests[3]
        ))
        .succeeds()
        .stdout_contains("a: OK")
        .stdout_contains("b: OK")
        .stdout_contains("c: OK")
        .stdout_contains("d: OK")
        .stdout_does_not_contain("e: FAILED")
        .stderr_contains("improperly formatted");
}

#[test]
fn test_check_sha2_tagged_variant() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("f");

    // SHA2-xxx is an alias to SHAxxx we don't output but we still recognize.
    let checksum_lines = [
        (
            "SHA224",
            "SHA2-224",
            "(f) = d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f",
        ),
        (
            "SHA256",
            "SHA2-256",
            "(f) = e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            "SHA384",
            "SHA2-384",
            "(f) = 38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b",
        ),
        (
            "SHA512",
            "SHA2-512",
            "(f) = cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e",
        ),
    ];

    for (basic, variant, digest) in checksum_lines {
        let stdin = format!("{basic} {digest}");
        log_info("stdin is: ", &stdin);
        scene
            .ucmd()
            .arg("--check")
            .arg("--algorithm=sha2")
            .pipe_in(stdin)
            .succeeds()
            .stdout_is("f: OK\n");

        // Check that the variant works the same
        let stdin = format!("{variant} {digest}");
        log_info("stdin is: ", &stdin);
        scene
            .ucmd()
            .arg("--check")
            .arg("--algorithm=sha2")
            .pipe_in(stdin)
            .succeeds()
            .stdout_is("f: OK\n");
    }
}

#[test]
fn test_check_sha2_tagged_missing_hint() {
    // SHA2 (<file>) = <digest>
    //
    // should fail and raise "improperly formatted" because SHA2 expects a
    // mandatory length hint.

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");

    // valid digest but missing hint
    let invalid_sha224 = "SHA2 (a) = d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f";
    // invalid digest
    let invalid = "SHA2 (b) = xxxx";

    ucmd.arg("-c")
        .pipe_in(format!("{invalid_sha224}\n{invalid}"))
        .fails()
        .stderr_contains("no properly formatted checksum lines found");
}

#[test]
fn test_check_tagged_leading_whitespace() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    at.touch("c");

    let digest = "d41d8cd98f00b204e9800998ecf8427e";

    ucmd.arg("-c")
        .pipe_in(format!(
            " \tMD5 (a) = {digest}\n\x0cMD5 (b) = {digest}\n\rMD5 (c) = {digest}\n"
        ))
        .succeeds()
        .stdout_is("a: OK\n")
        .stderr_contains("WARNING: 2 lines are improperly formatted");
}

#[test]
fn test_check_tagged_missing_algo() {
    // When checking tagged lines, if the algorithm is missing, print an "improperly
    // formatted" message rather than panic.

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");

    let invalid1 = "(a) = d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f";
    let invalid2 = "a) = d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f";
    let invalid3 = "(a = d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f";

    ucmd.arg("-c")
        .pipe_in(format!("{invalid1}\n{invalid2}\n{invalid3}"))
        .fails()
        .stderr_contains("no properly formatted checksum lines found");
}

/// Opens /dev/full, where every write fails with ENOSPC.
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn dev_full() -> std::fs::File {
    std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap()
}

#[rstest]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
#[case::after_ok(true, "")]
#[case::cannot_open(false, "cksum: missing: No such file or directory\n")]
fn test_check_write_error(#[case] after_ok: bool, #[case] stderr_before: &str) {
    // The first report line that cannot be written, an OK line or the line
    // of a file that cannot be opened, ends the check with exit 1. Nothing
    // after it is checked, so the missing file behind the OK line leaves no
    // trace.
    let (at, mut ucmd) = at_and_ucmd!();
    let ok = if after_ok {
        at.read("sha256_single_file.expected")
    } else {
        String::new()
    };
    at.write(
        "sums",
        &format!("{ok}SHA256 (missing) = {}\n", "0".repeat(64)),
    );
    ucmd.args(&["-c", "sums"])
        .set_stdout(dev_full())
        .fails_with_code(1)
        .stderr_is(format!(
            "{stderr_before}cksum: write error: No space left on device\n"
        ));
}

// Since Android 10, bionic opens /dev/null on a closed stdout before the program starts.
#[rstest]
#[cfg(all(unix, not(wasi_runner), not(target_os = "android")))]
#[case::stops_before_next_file("lorem_ipsum.txt missing", "")]
#[case::zero_flushes_at_exit(
    "--zero lorem_ipsum.txt missing",
    "cksum: missing: No such file or directory\n"
)]
#[case::check_report("-c sha256_single_file.expected", "")]
#[case::check_cannot_open("-c missing.sums", "cksum: missing: No such file or directory\n")]
fn test_closed_stdout(#[case] args: &str, #[case] stderr_before: &str) {
    // Run through a shell so the process really starts with fd 1 closed.
    let ts = TestScenario::new(util_name!());
    ts.fixtures.write(
        "missing.sums",
        &format!("SHA256 (missing) = {}\n", "0".repeat(64)),
    );
    ts.cmd("sh")
        .args(&["-c", &format!("\"$0\" {} {args} >&-", ts.util_name)])
        .arg(&ts.bin_path)
        .fails_with_code(1)
        .stderr_is(format!(
            "{stderr_before}cksum: write error: Bad file descriptor\n"
        ));
}

#[test]
fn test_check_tagged_blanks_around_equal_sign() {
    // Like GNU, accept any blanks, or none, around the '=' of a tagged line,
    // with or without a space before the '('.
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    let digest = "d41d8cd98f00b204e9800998ecf8427e";
    let lines = [
        format!("MD5(f) = {digest}"),
        format!("MD5 (f)= {digest}"),
        format!("MD5 (f) ={digest}"),
        format!("MD5 (f)={digest}"),
        format!("MD5 (f)\t=\t{digest}"),
        format!("MD5 (f)  =  {digest}"),
    ];

    ucmd.arg("-c")
        .pipe_in(lines.join("\n"))
        .succeeds()
        .stdout_only("f: OK\n".repeat(lines.len()));
}

#[test]
fn test_check_tagged_legacy_algo() {
    // The legacy algorithms have no tagged format. Report a line that uses one
    // of their tags as improperly formatted, and do not check the digest.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello\n");
    // The digests of "f", in decimal and in hexadecimal.
    let lines = [
        "CRC (f) = 3015617425",
        "CRC (f) = b3beab91",
        "CRC32B (f) = 909783072",
        "CRC32B (f) = 363a3020",
        "BSD (f) = 9073",
        "SYSV (f) = 021e",
    ];
    at.write("CHECKSUMS", &(lines.join("\n") + "\n"));

    ucmd.arg("--check")
        .arg("--warn")
        .arg("CHECKSUMS")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is(
            "cksum: CHECKSUMS: 1: improperly formatted CRC checksum line\n\
             cksum: CHECKSUMS: 2: improperly formatted CRC checksum line\n\
             cksum: CHECKSUMS: 3: improperly formatted CRC checksum line\n\
             cksum: CHECKSUMS: 4: improperly formatted CRC checksum line\n\
             cksum: CHECKSUMS: 5: improperly formatted CRC checksum line\n\
             cksum: CHECKSUMS: 6: improperly formatted CRC checksum line\n\
             cksum: CHECKSUMS: no properly formatted checksum lines found\n",
        );
}

#[test]
fn test_check_tagged_legacy_algo_keeps_warning_algo() {
    // A line with a legacy tag is improperly formatted. The warning keeps the
    // algorithm of the last valid tag.
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    at.write(
        "CHECKSUMS",
        "MD5 (f) = d41d8cd98f00b204e9800998ecf8427e\n\
         CRC (f) = ffffffff\n",
    );

    ucmd.arg("--check")
        .arg("--warn")
        .arg("CHECKSUMS")
        .succeeds()
        .stdout_is("f: OK\n")
        .stderr_is(
            "cksum: CHECKSUMS: 2: improperly formatted MD5 checksum line\n\
             cksum: WARNING: 1 line is improperly formatted\n",
        );
}

#[test]
fn test_check_warn_names_stdin() {
    // A warning about a line of a list read from stdin names it
    // 'standard input', as the other messages for a stdin list do.
    new_ucmd!()
        .args(&["-a", "md5", "--warn", "--check"])
        .pipe_in("x\n")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is(
            "cksum: 'standard input': 1: improperly formatted MD5 checksum line\n\
             cksum: 'standard input': no properly formatted checksum lines found\n",
        );
}

#[rstest]
#[case::md5("md5", "d41d8cd98f00b204e9800998ecf8427e")]
#[case::sha1("sha1", "da39a3ee5e6b4b0d3255bfef95601890afd80709")]
#[case::sha224("sha224", "d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f")]
#[case::sha256(
    "sha256",
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
)]
#[case::sha384(
    "sha384",
    "38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b"
)]
#[case::sha512(
    "sha512",
    "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
)]
#[case::sm3(
    "sm3",
    "1ab21d8355cfa17f8e61194831e81a8f22bec8c728fefb747ed035eb5082aa2b"
)]
fn test_check_untagged_with_invalid_length(#[case] algo: &str, #[case] digest: &str) {
    // issue #11202

    // Ensures that when checking untagged lines, if the provided algorithm is
    // one of `sha(224|256|384|512)`, digests whose length mismatches the
    // length of the given algorithm will report as "improperly formatted"
    // rather than a  FAILED check.

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");

    let good_checksum = format!("{digest}  a");
    let invalid_checksum = "e3b0  b";

    ucmd.arg("-a")
        .arg(algo)
        .arg("-c")
        .pipe_in(format!("{invalid_checksum}\n{good_checksum}"))
        .succeeds()
        .stdout_contains("a: OK")
        .stdout_does_not_contain("b: FAILED")
        .stderr_contains("WARNING: 1 line is improperly formatted");
}

#[rstest]
#[case::md5("MD5", "d41d8cd98f00b204e9800998ecf8427e")]
#[case::sha256(
    "SHA256",
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
)]
#[case::sha2_256(
    "SHA2-256",
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
)]
#[case::sha3_256(
    "SHA3-256",
    "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
)]
fn test_check_tagged_with_invalid_length(#[case] tag: &str, #[case] digest: &str) {
    // A tagged digest whose length does not match the algorithm is an
    // improperly formatted line, not a FAILED check.
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");

    ucmd.arg("-c")
        .pipe_in(format!("{tag} (a) = {digest}\n{tag} (b) = e3b0\n"))
        .succeeds()
        .stdout_is("a: OK\n")
        .stderr_is("cksum: WARNING: 1 line is improperly formatted\n");
}

#[test]
fn test_check_algo() {
    for algo in ["bsd", "sysv", "crc", "crc32b"] {
        new_ucmd!()
            .arg("-a")
            .arg(algo)
            .arg("--check")
            .arg("lorem_ipsum.txt")
            .fails()
            .no_stdout()
            .stderr_contains(
                "cksum: --check is not supported with --algorithm={bsd,sysv,crc,crc32b}",
            );
    }
}

#[test]
fn test_length_with_wrong_algorithm() {
    new_ucmd!()
        .arg("--length=16")
        .arg("--algorithm=md5")
        .arg("lorem_ipsum.txt")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(
            "cksum: --length is only supported with --algorithm blake2b, sha2, or sha3",
        );

    new_ucmd!()
        .arg("--length=16")
        .arg("--algorithm=md5")
        .arg("-c")
        .arg("foo.sums")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(
            "cksum: --length is only supported with --algorithm blake2b, sha2, or sha3",
        );
}

/// Giving --length to a wrong algorithm doesn't fail if the length is zero
#[test]
fn test_length_is_zero_with_wrong_algorithm() {
    for algo in ["md5", "crc", "sha1", "sha224", "sha256", "sha384", "sha512"] {
        new_ucmd!()
            .arg("--length=0")
            .args(&["-a", algo])
            .arg("lorem_ipsum.txt")
            .succeeds()
            .no_stderr()
            .stdout_is_fixture(format!("{algo}_single_file.expected"));
    }
}

#[test]
fn test_length_not_supported() {
    new_ucmd!()
        .arg("--length=15")
        .arg("lorem_ipsum.txt")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(
            "cksum: --length is only supported with --algorithm blake2b, sha2, or sha3",
        );

    new_ucmd!()
        .arg("-l")
        .arg("158")
        .arg("-c")
        .arg("-a")
        .arg("crc")
        .arg("/tmp/xxx")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(
            "cksum: --length is only supported with --algorithm blake2b, sha2, or sha3",
        );
}

#[test]
fn test_blake2b_length() {
    new_ucmd!()
        .arg("--length=16")
        .arg("--algorithm=blake2b")
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .stdout_contains(
            "BLAKE2b-16 (lorem_ipsum.txt) = 7e2f\nBLAKE2b-16 (alice_in_wonderland.txt) = a546",
        );
}

#[test]
fn test_blake2b_length_greater_than_512() {
    for l in ["513", "1024", "73786976294838206464"] {
        new_ucmd!()
            .arg("--algorithm=blake2b")
            .arg("--length")
            .arg(l)
            .arg("lorem_ipsum.txt")
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains(format!("invalid length: '{l}'"))
            .stderr_contains("maximum digest length for 'BLAKE2b' is 512 bits");
    }
}

#[test]
fn test_blake2b_length_nan() {
    for l in ["foo", "512x", "x512", "0xff"] {
        new_ucmd!()
            .arg("--algorithm=blake2b")
            .arg("--length")
            .arg(l)
            .arg("lorem_ipsum.txt")
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains(format!("invalid length: '{l}'"));
    }
}

#[test]
fn test_blake2b_length_is_zero() {
    new_ucmd!()
        .arg("--length=0")
        .arg("--algorithm=blake2b")
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .no_stderr()
        .stdout_is_fixture("length_is_zero.expected");
}

#[test]
fn test_blake2b_length_repeated() {
    new_ucmd!()
        .arg("--length=10")
        .arg("--length=123456")
        .arg("--length=0")
        .arg("--algorithm=blake2b")
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .no_stderr()
        .stdout_is_fixture("length_is_zero.expected");
}

#[test]
fn test_blake2b_length_invalid() {
    for len in [
        "1", "01", // Odd
        "",
    ] {
        new_ucmd!()
            .arg("--length")
            .arg(len)
            .arg("--algorithm=blake2b")
            .arg("lorem_ipsum.txt")
            .arg("alice_in_wonderland.txt")
            .fails_with_code(1)
            .stderr_contains(format!("invalid length: '{len}'"));
    }
}

#[apply(test_all_algos)]
fn test_raw_single_file(#[case] algo: &str) {
    new_ucmd!()
        .arg("--raw")
        .arg("lorem_ipsum.txt")
        .arg(format!("--algorithm={algo}"))
        .succeeds()
        .no_stderr()
        .stdout_is_fixture_bytes(format!("raw/{algo}_single_file.expected"));
}

#[test]
fn test_raw_multiple_files() {
    new_ucmd!()
        .arg("--raw")
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("cksum: the --raw option is not supported with multiple files");
}

#[test]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn test_write_error() {
    // A normal line fails at its newline. The raw digest has no newline, so
    // only a flush reports its write error.
    for args in [&["lorem_ipsum.txt"][..], &["--raw", "lorem_ipsum.txt"]] {
        new_ucmd!()
            .args(args)
            .set_stdout(dev_full())
            .fails_with_code(1)
            .stderr_is("cksum: write error: No space left on device\n");
    }
}

#[test]
fn test_base64_raw_conflicts() {
    new_ucmd!()
        .arg("--base64")
        .arg("--raw")
        .arg("lorem_ipsum.txt")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("--base64")
        .stderr_contains("cannot be used with")
        .stderr_contains("--raw");
}

#[apply(test_all_algos)]
fn test_base64_single_file(#[case] algo: &str) {
    new_ucmd!()
        .arg("--base64")
        .arg("lorem_ipsum.txt")
        .arg(format!("--algorithm={algo}"))
        .succeeds()
        .no_stderr()
        .stdout_is_fixture_bytes(format!("base64/{algo}_single_file.expected"));
}

#[test]
fn test_base64_multiple_files() {
    new_ucmd!()
        .arg("--base64")
        .arg("--algorithm=md5")
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .no_stderr()
        .stdout_is_fixture_bytes("base64/md5_multiple_files.expected");
}

#[test]
fn test_fail_on_folder() {
    let (at, mut ucmd) = at_and_ucmd!();

    let folder_name = "a_folder";
    at.mkdir(folder_name);

    ucmd.arg(folder_name)
        .fails()
        .no_stdout()
        .stderr_contains(format!("cksum: {folder_name}: Is a directory"));
}

#[apply(test_all_algos)]
fn test_all_algorithms_fail_on_folder(#[case] algo: &str) {
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;

    let folder_name = "a_folder";
    at.mkdir(folder_name);

    scene
        .ucmd()
        .arg(format!("--algorithm={algo}"))
        .arg(folder_name)
        .fails()
        .no_stdout()
        .stderr_contains(format!("cksum: {folder_name}: Is a directory"));
}

#[cfg(unix)]
#[test]
fn test_check_error_incorrect_format() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("checksum", "e5773576fc75ff0f8eba14f61587ae28  README.md");

    scene
        .ucmd()
        .arg("-c")
        .arg("checksum")
        .fails()
        .stderr_contains("no properly formatted checksum lines found");
}

#[cfg(unix)]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_dev_null() {
    let scene = TestScenario::new(util_name!());

    scene
        .ucmd()
        .arg("--tag")
        .arg("--untagged")
        .arg("--algorithm=md5")
        .arg("/dev/null")
        .succeeds()
        .stdout_contains("d41d8cd98f00b204e9800998ecf8427e ");
}

#[cfg(unix)]
#[test]
fn test_blake2b_default_length() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("f");

    scene
        .ucmd()
        .arg("-a")
        .arg("blake2b")
        .arg("-l512")
        .arg("f")
        .succeeds()
        .stdout_contains("BLAKE2b (f) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce");

    // test also the read
    at.write("checksum", "BLAKE2b (f) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce");
    scene
        .ucmd()
        .arg("--check")
        .arg("checksum")
        .succeeds()
        .stdout_contains("f: OK");

    scene
        .ucmd()
        .arg("--status")
        .arg("--check")
        .arg("checksum")
        .succeeds()
        .no_output();
}

#[test]
fn test_reset_binary() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("f");

    scene
        .ucmd()
        .arg("--binary")
        .arg("--tag")
        .arg("--untagged")
        .arg("--algorithm=md5")
        .arg("f")
        .succeeds()
        .stdout_contains("d41d8cd98f00b204e9800998ecf8427e *");
}

#[test]
fn test_reset_binary_but_set() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("f");

    scene
        .ucmd()
        .arg("--binary")
        .arg("--tag")
        .arg("--untagged")
        .arg("--binary")
        .arg("--algorithm=md5")
        .arg("f")
        .succeeds()
        .stdout_contains("d41d8cd98f00b204e9800998ecf8427e *");
}

mod output_format {
    use super::*;

    #[test]
    fn test_text_tag() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("f");

        ucmd.arg("--text")
            .arg("--tag")
            .args(&["-a", "md5"])
            .arg("f")
            .fails();
    }

    #[test]
    fn test_text_no_untagged() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("f");

        // --text without --untagged fails
        ucmd.arg("--text")
            .args(&["-a", "md5"])
            .arg("f")
            .fails_with_code(1)
            .stderr_contains("--text mode is only supported with --untagged");
    }

    #[test]
    fn test_text_binary() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("f");

        // --binary overwrites --text, thus no error is raised
        ucmd.arg("--text")
            .arg("--binary")
            .args(&["-a", "md5"])
            .arg("f")
            .succeeds()
            // No --untagged, tagged output is used
            .stdout_contains("f) = d41d8cd98f00b204e9800998ecf8427e");
    }

    #[test]
    fn test_text_binary_untagged() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("f");

        // --binary overwrites --text
        ucmd.arg("--text")
            .arg("--binary")
            .arg("--untagged")
            .args(&["-a", "md5"])
            .arg("f")
            .succeeds()
            // Untagged output is used
            .stdout_contains("d41d8cd98f00b204e9800998ecf8427e *");
    }
}

#[test]
fn test_binary_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("f");

    scene
        .ucmd()
        .arg("--untagged")
        .arg("-b")
        .arg("--algorithm=md5")
        .arg("f")
        .succeeds()
        .stdout_contains("d41d8cd98f00b204e9800998ecf8427e *");

    scene
        .ucmd()
        .arg("--tag")
        .arg("--untagged")
        .arg("--binary")
        .arg("--algorithm=md5")
        .arg("f")
        .succeeds()
        .stdout_contains("d41d8cd98f00b204e9800998ecf8427e *");

    scene
        .ucmd()
        .arg("--tag")
        .arg("--untagged")
        .arg("--binary")
        .arg("--algorithm=md5")
        .arg("raw/blake2b_single_file.expected")
        .succeeds()
        .stdout_contains("7e297c07ed8e053600092f91bdd1dad7 *");

    new_ucmd!()
        .arg("--tag")
        .arg("--untagged")
        .arg("--binary")
        .arg("--algorithm=md5")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is("cd724690f7dc61775dfac400a71f2caa *lorem_ipsum.txt\n");

    new_ucmd!()
        .arg("--untagged")
        .arg("--binary")
        .arg("--algorithm=md5")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is("cd724690f7dc61775dfac400a71f2caa *lorem_ipsum.txt\n");

    new_ucmd!()
        .arg("--binary")
        .arg("--untagged")
        .arg("--algorithm=md5")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is("cd724690f7dc61775dfac400a71f2caa *lorem_ipsum.txt\n");

    new_ucmd!()
        .arg("-a")
        .arg("md5")
        .arg("--binary")
        .arg("--untagged")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is("cd724690f7dc61775dfac400a71f2caa *lorem_ipsum.txt\n");

    new_ucmd!()
        .arg("-a")
        .arg("md5")
        .arg("--binary")
        .arg("--tag")
        .arg("--untagged")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is("cd724690f7dc61775dfac400a71f2caa *lorem_ipsum.txt\n");
}

#[test]
fn test_folder_and_file() {
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;

    let folder_name = "a_folder";
    at.mkdir(folder_name);

    scene
        .ucmd()
        .arg(folder_name)
        .arg("lorem_ipsum.txt")
        .fails()
        .stderr_contains(format!("cksum: {folder_name}: Is a directory"))
        .stdout_is_fixture("crc_single_file.expected");
}

#[rstest]
#[case::check_only_flag(
    &["--status"],
    "the --status option is meaningful only when verifying checksums"
)]
#[case::tag_with_check(
    &["--check", "--tag"],
    "the --tag option is meaningless when verifying checksums"
)]
#[case::binary_with_check(
    &["--check", "--binary"],
    "the --binary and --text options are meaningless when verifying checksums"
)]
#[case::zero_with_check(
    &["--zero", "--tag", "-c", "f"],
    "the --zero option is not supported when verifying checksums"
)]
#[case::text_without_untagged(
    &["-a", "md5", "--text"],
    "--text mode is only supported with --untagged"
)]
fn test_conflicting_options(#[case] args: &[&str], #[case] msg: &str) {
    new_ucmd!().args(args).fails_with_code(1).usage_error(msg);
}

#[test]
fn test_check_algo_err() {
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;

    at.touch("f");

    scene
        .ucmd()
        .arg("-a")
        .arg("sm3")
        .arg("--check")
        .arg("f")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("cksum: f: no properly formatted checksum lines found");
}

#[test]
fn test_check_pipe() {
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;

    at.touch("f");

    scene
        .ucmd()
        .arg("--check")
        .arg("-")
        .pipe_in("f")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("cksum: 'standard input': no properly formatted checksum lines found");
}

// When the checksum list is read from stdin, a line naming '-' is improperly
// formatted, yet it still sets the line format. From a file, '-' reads stdin.
#[rstest]
// The algorithm in the warning comes from the line.
#[case::tagged(
    &["--warn", "--check", "-"],
    "MD5 (-) = {d}\nMD5 (a) = {d}\n",
    "a: OK\n",
    "cksum: 'standard input': 1: improperly formatted MD5 checksum line\n\
    cksum: WARNING: 1 line is improperly formatted\n",
    0
)]
// The first line sets the two-space format, so the single-space line is improper.
#[case::keeps_line_format(
    &["-a", "md5", "--check"],
    "{d}  -\n{d} a\n",
    "",
    "cksum: 'standard input': no properly formatted checksum lines found\n",
    1
)]
#[case::list_from_file(&["-a", "md5", "--check", "list"], "a\n", "-: OK\n", "", 0)]
fn test_check_line_naming_stdin(
    #[case] args: &[&str],
    #[case] stdin: &str,
    #[case] stdout: &str,
    #[case] stderr: &str,
    #[case] code: i32,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    let digest = "60b725f10c9c85c70d97880dfe8191b3";
    at.write("a", "a\n");
    at.write("list", &format!("{digest}  -\n"));
    ucmd.args(args)
        .pipe_in(stdin.replace("{d}", digest))
        .run()
        .code_is(code)
        .stdout_is(stdout)
        .stderr_is(stderr);
}

#[test]
fn test_cksum_check_empty_line() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("f");
    at.write("CHECKSUM", "\
    SHA384 (f) = 38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b\n\
    BLAKE2b (f) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce\n\
    BLAKE2b-384 (f) = b32811423377f52d7862286ee1a72ee540524380fda1724a6f25d7978c6fd3244a6caf0498812673c5e05ef583825100\n\
    SM3 (f) = 1ab21d8355cfa17f8e61194831e81a8f22bec8c728fefb747ed035eb5082aa2b\n\n");
    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .succeeds()
        .stdout_contains("f: OK\nf: OK\nf: OK\nf: OK\n")
        .stderr_does_not_contain("line is improperly formatted");
}

#[test]
fn test_cksum_check_space() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("f");
    at.write("CHECKSUM", "\
    SHA384 (f) = 38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b\n\
    BLAKE2b (f) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce\n\
    BLAKE2b-384 (f) = b32811423377f52d7862286ee1a72ee540524380fda1724a6f25d7978c6fd3244a6caf0498812673c5e05ef583825100\n\
    SM3 (f) = 1ab21d8355cfa17f8e61194831e81a8f22bec8c728fefb747ed035eb5082aa2b\n  \n");
    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .succeeds()
        .stdout_contains("f: OK\nf: OK\nf: OK\nf: OK\n")
        .stderr_contains("line is improperly formatted");
}

#[test]
fn test_cksum_check_leading_info() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("f");
    at.write("CHECKSUM", "\
     \\SHA384 (f) = 38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b\n\
     \\BLAKE2b (f) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce\n\
     \\BLAKE2b-384 (f) = b32811423377f52d7862286ee1a72ee540524380fda1724a6f25d7978c6fd3244a6caf0498812673c5e05ef583825100\n\
     \\SM3 (f) = 1ab21d8355cfa17f8e61194831e81a8f22bec8c728fefb747ed035eb5082aa2b\n");
    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .succeeds()
        .stdout_contains("f: OK\nf: OK\nf: OK\nf: OK\n");
}

#[test]
fn test_cksum_check() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("f");
    at.write("CHECKSUM", "\
    SHA384 (f) = 38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b\n\
    BLAKE2b (f) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce\n\
    BLAKE2b-384 (f) = b32811423377f52d7862286ee1a72ee540524380fda1724a6f25d7978c6fd3244a6caf0498812673c5e05ef583825100\n\
    SM3 (f) = 1ab21d8355cfa17f8e61194831e81a8f22bec8c728fefb747ed035eb5082aa2b\n");
    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .succeeds()
        .stdout_contains("f: OK\nf: OK\nf: OK\nf: OK\n")
        .stderr_does_not_contain("line is improperly formatted");
    scene
        .ucmd()
        .arg("--check")
        .arg("--strict")
        .arg("CHECKSUM")
        .succeeds()
        .stdout_contains("f: OK\nf: OK\nf: OK\nf: OK\n")
        .stderr_does_not_contain("line is improperly formatted");
    // inject invalid content
    at.append("CHECKSUM", "incorrect data");
    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .succeeds()
        .stdout_contains("f: OK\nf: OK\nf: OK\nf: OK\n")
        .stderr_contains("line is improperly formatted");
    scene
        .ucmd()
        .arg("--check")
        .arg("--strict")
        .arg("CHECKSUM")
        .fails()
        .stdout_contains("f: OK\nf: OK\nf: OK\nf: OK\n")
        .stderr_contains("line is improperly formatted");
}

#[test]
fn test_cksum_check_case() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("f");
    at.write(
        "CHECKSUM",
        "Sha1 (f) = da39a3ee5e6b4b0d3255bfef95601890afd80709\n",
    );
    scene.ucmd().arg("--check").arg("CHECKSUM").fails();
}

#[test]
fn test_cksum_check_invalid() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let commands = [vec!["-a", "sha384"]];
    at.touch("f");
    at.touch("CHECKSUM");
    for command in &commands {
        let result = scene.ucmd().args(command).arg("f").succeeds();
        at.append("CHECKSUM", result.stdout_str());
    }
    // inject invalid content
    at.append("CHECKSUM", "again incorrect data\naze\n");
    scene
        .ucmd()
        .arg("--check")
        .arg("--strict")
        .arg("CHECKSUM")
        .fails()
        .stdout_contains("f: OK\n")
        .stderr_contains("2 lines");

    // without strict, it passes
    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .succeeds()
        .stdout_contains("f: OK\n")
        .stderr_contains("2 lines");
}

#[test]
fn test_cksum_check_failed() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let commands = [vec!["-a", "sha384"]];
    at.touch("f");
    at.touch("CHECKSUM");
    for command in &commands {
        let result = scene.ucmd().args(command).arg("f").succeeds();
        at.append("CHECKSUM", result.stdout_str());
    }
    // inject invalid content
    at.append("CHECKSUM", "again incorrect data\naze\nSM3 (input) = 7cfb120d4fabea2a904948538a438fdb57c725157cb40b5aee8d937b8351477e\n");

    let result = scene
        .ucmd()
        .arg("--check")
        .arg("--strict")
        .arg("CHECKSUM")
        .fails();

    assert!(
        result
            .stderr_str()
            .contains("input: No such file or directory")
    );
    assert!(
        result
            .stderr_str()
            .contains("2 lines are improperly formatted\n")
    );
    assert!(
        result
            .stderr_str()
            .contains("1 listed file could not be read\n")
    );
    assert!(result.stdout_str().contains("f: OK\n"));

    // without strict
    let result = scene.ucmd().arg("--check").arg("CHECKSUM").fails();

    assert!(
        result
            .stderr_str()
            .contains("input: No such file or directory")
    );
    assert!(
        result
            .stderr_str()
            .contains("2 lines are improperly formatted\n")
    );
    assert!(
        result
            .stderr_str()
            .contains("1 listed file could not be read\n")
    );
    assert!(result.stdout_str().contains("f: OK\n"));

    // tests with two files
    at.touch("CHECKSUM2");
    at.write("f2", "42");
    for command in &commands {
        let result = scene.ucmd().args(command).arg("f2").succeeds();
        at.append("CHECKSUM2", result.stdout_str());
    }
    // inject invalid content
    at.append("CHECKSUM2", "again incorrect data\naze\nSM3 (input2) = 7cfb120d4fabea2a904948538a438fdb57c725157cb40b5aee8d937b8351477e\n");
    at.append("CHECKSUM2", "again incorrect data\naze\nSM3 (input2) = 7cfb120d4fabea2a904948538a438fdb57c725157cb40b5aee8d937b8351477e\n");

    let result = scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .arg("CHECKSUM2")
        .fails();
    println!("result.stderr_str() {}", result.stderr_str());
    println!("result.stdout_str() {}", result.stdout_str());
    assert!(
        result
            .stderr_str()
            .contains("input2: No such file or directory")
    );
    assert!(
        result
            .stderr_str()
            .contains("4 lines are improperly formatted\n")
    );
    assert!(
        result
            .stderr_str()
            .contains("2 listed files could not be read\n")
    );
    assert!(result.stdout_str().contains("f: OK\n"));
    assert!(result.stdout_str().contains("2: OK\n"));
}

#[test]
fn test_check_md5_format() {
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;
    at.touch("empty");
    at.write("f", "d41d8cd98f00b204e9800998ecf8427e *empty\n");

    scene
        .ucmd()
        .arg("-a")
        .arg("md5")
        .arg("--check")
        .arg("f")
        .succeeds()
        .stdout_contains("empty: OK");

    // with a second file
    at.write("not-empty", "42");
    at.write("f2", "a1d0c6e83f027327d8461063f4ac58a6 *not-empty\n");

    scene
        .ucmd()
        .arg("-a")
        .arg("md5")
        .arg("--check")
        .arg("f")
        .arg("f2")
        .succeeds()
        .stdout_contains("empty: OK")
        .stdout_contains("not-empty: OK");
}

#[test]
fn test_check_untagged_blanks() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("a");
    let digest = "d41d8cd98f00b204e9800998ecf8427e";

    for line in [
        format!(" {digest}  a"),
        format!("{digest}\t*a"),
        format!("{digest}\ta"),
    ] {
        scene
            .ucmd()
            .args(&["-a", "md5", "--check"])
            .pipe_in(format!("{line}\n"))
            .succeeds()
            .stdout_only("a: OK\n");
    }
}

#[test]
fn test_check_untagged_flag_without_file_name() {
    // Once the first line sets the two-space format, such a line is improperly
    // formatted rather than a check of the file "".
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    let digest = "d41d8cd98f00b204e9800998ecf8427e";

    ucmd.arg("-a")
        .arg("md5")
        .arg("--check")
        .pipe_in(format!("{digest}  a\n{digest}  \n{digest} *\n"))
        .succeeds()
        .stdout_is("a: OK\n")
        .stderr_contains("WARNING: 2 lines are improperly formatted");
}

#[test]
#[cfg(all(not(windows), feature = "b2sum"))]
fn test_check_untagged_without_file_name() {
    let scene = TestScenario::new(util_name!());
    let digest = "786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce";

    for (util, args) in [("cksum", vec!["-a", "blake2b"]), ("b2sum", vec![])] {
        for line in [format!("{digest} "), format!(" {digest}\t")] {
            scene
                .ccmd(util)
                .args(&args)
                .arg("--check")
                .pipe_in(format!("{line}\n"))
                .fails_with_code(1)
                .stdout_is("'': FAILED open or read\n")
                .stderr_is(format!(
                    "{util}: '': No such file or directory\n\
                    {util}: WARNING: 1 listed file could not be read\n"
                ));
        }
    }
}

#[test]
#[cfg(not(windows))]
fn test_check_untagged_blank_or_star_as_file_name() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write(" ", "a\n");
    at.write("*", "a\n");
    let digest = "60b725f10c9c85c70d97880dfe8191b3";

    for (line, name) in [(format!("{digest}  "), " "), (format!(" {digest}\t*"), "*")] {
        scene
            .ucmd()
            .args(&["-a", "md5", "--check"])
            .pipe_in(format!("{line}\n"))
            .succeeds()
            .stdout_only(format!("'{name}': OK\n"));
    }
}

// The digest in check mode must be computed over the raw bytes of the file:
// on Windows, no CRLF -> LF conversion must happen (matching generation).
#[test]
fn test_check_crlf_file_hashed_as_raw_bytes() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // md5 of the raw bytes b"abc\r\nd\r"; hashing with CRLF converted to LF
    // would yield b7597fc3635cfc9b646eee54636dfa5a instead.
    at.write_bytes("f", b"abc\r\nd\r");
    at.write("CHECKSUM", "e5bd2e073913d2cb78174d5be11ab1e9  f\n");

    scene
        .ucmd()
        .arg("-a")
        .arg("md5")
        .arg("--check")
        .arg("CHECKSUM")
        .succeeds()
        .stdout_contains("f: OK");

    // Same with the binary marker `*`.
    at.write("CHECKSUM_BINARY", "e5bd2e073913d2cb78174d5be11ab1e9 *f\n");

    scene
        .ucmd()
        .arg("-a")
        .arg("md5")
        .arg("--check")
        .arg("CHECKSUM_BINARY")
        .succeeds()
        .stdout_contains("f: OK");
}

// The CR that ends a last line with no LF is not part of the line.
#[rstest]
#[case::untagged("60b725f10c9c85c70d97880dfe8191b3  a\r")]
#[case::tagged("MD5 (a) = 60b725f10c9c85c70d97880dfe8191b3\r")]
#[case::only_cr("60b725f10c9c85c70d97880dfe8191b3  a\n\r")]
fn test_check_last_line_cr_without_lf(#[case] list: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "a\n");
    at.write("CHECKSUM", list);

    ucmd.args(&["-a", "md5", "--check", "CHECKSUM"])
        .succeeds()
        .stdout_only("a: OK\n");
}

// Manage the mixed behavior
// cksum --check -a sm3 CHECKSUMS
// when CHECKSUM contains among other lines:
// SHA384 (input) = f392fd0ae43879ced890c665a1d47179116b5eddf6fb5b49f4982746418afdcbd54ba5eedcd422af3592f57f666da285
#[test]
fn test_cksum_mixed() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let commands = [
        vec!["-a", "sha384"],
        vec!["-a", "blake2b"],
        vec!["-a", "blake2b", "-l", "384"],
        vec!["-a", "sm3"],
    ];
    at.touch("f");
    at.touch("CHECKSUM");
    for command in &commands {
        let result = scene.ucmd().args(command).arg("f").succeeds();
        at.append("CHECKSUM", result.stdout_str());
    }
    println!("Content of CHECKSUM:\n{}", at.read("CHECKSUM"));
    let result = scene
        .ucmd()
        .arg("--check")
        .arg("-a")
        .arg("sm3")
        .arg("CHECKSUM")
        .succeeds();

    println!("result.stderr_str() {}", result.stderr_str());
    println!("result.stdout_str() {}", result.stdout_str());
    assert!(result.stdout_str().contains("f: OK"));
    assert!(
        result
            .stderr_str()
            .contains("3 lines are improperly formatted")
    );
}

#[test]
fn test_cksum_garbage() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Incorrect data at the start
    at.write(
        "check-file",
        "garbage MD5 (README.md) = e5773576fc75ff0f8eba14f61587ae28",
    );
    scene
        .ucmd()
        .arg("--check")
        .arg("check-file")
        .fails()
        .stderr_contains("check-file: no properly formatted checksum lines found");

    // Incorrect data at the end
    at.write(
        "check-file",
        "MD5 (README.md) = e5773576fc75ff0f8eba14f61587ae28 garbage",
    );
    scene
        .ucmd()
        .arg("--check")
        .arg("check-file")
        .fails()
        .stderr_contains("check-file: no properly formatted checksum lines found");
}

#[test]
fn test_md5_bits() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(
        "f",
        "MD5-65536 (README.md) = e5773576fc75ff0f8eba14f61587ae28\n",
    );

    ucmd.arg("-c")
        .arg("f")
        .fails()
        .stderr_contains("f: no properly formatted checksum lines found");
}

// Each digest is correct for the empty file, so only the length suffix is wrong.
#[rstest]
#[case::not_a_number("MD5", "MD5-abc (f) = d41d8cd98f00b204e9800998ecf8427e")]
#[case::leading_zero("BLAKE2b", "BLAKE2b-08 (f) = 2e")]
#[case::zero(
    "BLAKE2b",
    "BLAKE2b-0 (f) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce"
)]
#[case::plus_sign(
    "SHA3",
    "SHA3-+256 (f) = a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
)]
fn test_check_tag_with_malformed_length_suffix(#[case] algo: &str, #[case] line: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    at.write("sums", &format!("{line}\n"));

    ucmd.args(&["--check", "--warn", "sums"])
        .fails_with_code(1)
        .stderr_only(format!(
            "cksum: sums: 1: improperly formatted {algo} checksum line\n\
             cksum: sums: no properly formatted checksum lines found\n"
        ));
}

#[test]
fn test_blake2b_check_digest_too_long() {
    let (at, mut ucmd) = at_and_ucmd!();
    // The referenced file must exist: the digest length is only used once the
    // line is accepted and the file is about to be hashed.
    at.write("f1", "content\n");
    // 65 bytes, above the 64 bytes BLAKE2b maximum.
    at.write("sums", &format!("{}  f1\n", "a".repeat(130)));

    ucmd.args(&["-a", "blake2b", "-c", "sums"])
        .fails_with_code(1)
        .stderr_contains("sums: no properly formatted checksum lines found");
}

#[test]
fn test_blake2b_bits() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(
        "f",
        "BLAKE2b-257 (README.md) = f9a984b70cf9a7549920864860fd1131c9fb6c0552def0b6dcce1d87b4ec4c5d\n"
    );

    ucmd.arg("-c")
        .arg("f")
        .fails()
        .stderr_contains("f: no properly formatted checksum lines found");
}

#[test]
fn test_bsd_case() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("f", "bSD (README.md) = 0000\n");

    scene
        .ucmd()
        .arg("-c")
        .arg("f")
        .fails()
        .stderr_contains("f: no properly formatted checksum lines found");
    at.write("f", "BsD (README.md) = 0000\n");

    scene
        .ucmd()
        .arg("-c")
        .arg("f")
        .fails()
        .stderr_contains("f: no properly formatted checksum lines found");
}

#[test]
fn test_blake2d_tested_with_sha1() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(
        "f",
        "BLAKE2b (f) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce\n"
    );

    ucmd.arg("-a")
        .arg("sha1")
        .arg("-c")
        .arg("f")
        .fails()
        .stderr_contains("f: no properly formatted checksum lines found");
}

#[test]
fn test_unknown_sha() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "SHA4 (README.md) = 00000000\n");

    ucmd.arg("-c")
        .arg("f")
        .fails()
        .stderr_contains("f: no properly formatted checksum lines found");
}

#[test]
fn test_check_directory_error() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("d");
    at.write(
        "f",
        "BLAKE2b (d) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce\n"
    );
    #[cfg(not(windows))]
    let err_msg = "cksum: d: Is a directory\n";
    #[cfg(windows)]
    let err_msg = "cksum: d: Permission denied\n";
    ucmd.arg("--check")
        .arg("f")
        .fails()
        .stderr_contains(err_msg);
}

#[test]
fn test_check_base64_hashes() {
    let hashes = "MD5 (empty) = 1B2M2Y8AsgTpgAmY7PhCfg==\nSHA256 (empty) = 47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=\nBLAKE2b (empty) = eGoC90IBWQPGxv2FJVLScpEvR0DhWEdhiobiF/cfVBnSXhAxr+5YUxOJZESTTrBLkDpoWxRIt1XVb3Aa/pvizg==\n";

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("empty");
    at.write("check", hashes);

    scene
        .ucmd()
        .arg("--check")
        .arg("check")
        .succeeds()
        .stdout_is("empty: OK\nempty: OK\nempty: OK\n");
}

// A single space can follow a base64 digest, as it can follow a hexadecimal one.
#[test]
fn test_check_base64_digest_single_space() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "a\n");
    at.write("CHECKSUM", "YLcl8QychccNl4gN/oGRsw== a\n");

    ucmd.args(&["-a", "md5", "--check", "CHECKSUM"])
        .succeeds()
        .stdout_only("a: OK\n");
}

#[test]
fn test_several_files_error_mgmt() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // don't exist
    scene
        .ucmd()
        .arg("--check")
        .arg("empty")
        .arg("incorrect")
        .fails()
        .stderr_contains("empty: No such file ")
        .stderr_contains("incorrect: No such file ");

    at.touch("empty");
    at.touch("incorrect");

    // exists but incorrect
    scene
        .ucmd()
        .arg("--check")
        .arg("empty")
        .arg("incorrect")
        .fails()
        .stderr_contains("empty: no properly ")
        .stderr_contains("incorrect: no properly ");
}

#[test]
fn test_check_unknown_checksum_file() {
    let scene = TestScenario::new(util_name!());

    scene
        .ucmd()
        .arg("--check")
        .arg("missing")
        .fails()
        .stderr_only("cksum: missing: No such file or directory\n");
}

#[test]
fn test_check_comment_line() {
    // A comment in a checksum file shall be discarded unnoticed.

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("foo", "foo-content\n");
    at.write(
        "CHECKSUM-sha1",
        "\
        # This is a comment\n\
        SHA1 (foo) = 058ab38dd3603703b3a7063cf95dc51a4286b6fe\n\
        # next comment is empty\n#",
    );

    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM-sha1")
        .succeeds()
        .stdout_contains("foo: OK")
        .no_stderr();
}

#[test]
fn test_check_comment_only() {
    // A file only filled with comments is equivalent to an empty file,
    // and therefore produces an error.

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("CHECKSUM", "# This is a comment\n");

    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .fails()
        .stderr_contains("no properly formatted checksum lines found");
}

#[test]
fn test_check_comment_leading_space() {
    // A comment must have its '#' in first position on the line.
    // A space before it will raise a warning for improperly formatted line.

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("foo", "foo-content\n");
    at.write(
        "CHECKSUM-sha1",
        " # This is a comment\n\
        SHA1 (foo) = 058ab38dd3603703b3a7063cf95dc51a4286b6fe\n",
    );

    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM-sha1")
        .succeeds()
        .stdout_contains("foo: OK")
        .stderr_contains("WARNING: 1 line is improperly formatted");
}

/// This test checks alignment with GNU's error handling.
/// Windows has a different logic and is guarded by [`test_check_directory_error`].
#[cfg(not(windows))]
#[test]
fn test_check_failed_to_read() {
    // check `cksum`'s behavior when encountering directories or non existing files

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write(
        "CHECKSUM",
        "SHA1 (dir) = ffffffffffffffffffffffffffffffffffffffff\n\
        SHA1 (not-file) = ffffffffffffffffffffffffffffffffffffffff\n",
    );
    at.mkdir("dir");

    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .fails()
        .stdout_is(
            "dir: FAILED open or read\n\
            not-file: FAILED open or read\n",
        )
        .stderr_contains("cksum: WARNING: 2 listed files could not be read");

    // check with `--ignore-missing`
    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .arg("--ignore-missing")
        .fails()
        .stdout_is("dir: FAILED open or read\n")
        .stderr_contains("cksum: WARNING: 1 listed file could not be read");
}

#[test]
#[cfg(not(windows))]
fn test_check_ignore_missing_unopenable_file() {
    // `--ignore-missing` excuses a file that is absent, not one that is
    // present but cannot be opened. The latter is still a failed read.

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("f", "data\n");
    at.write(
        "CHECKSUM",
        "SHA1 (f) = c5d84736ba451747dd5f0eb9d17e104f3697ef47\n\
        SHA1 (f/sub) = ffffffffffffffffffffffffffffffffffffffff\n\
        SHA1 (not-file) = ffffffffffffffffffffffffffffffffffffffff\n",
    );

    scene
        .ucmd()
        .arg("--check")
        .arg("--ignore-missing")
        .arg("CHECKSUM")
        .fails()
        .stdout_is(
            "f: OK\n\
            f/sub: FAILED open or read\n",
        )
        .stderr_contains("cksum: WARNING: 1 listed file could not be read");
}

#[test]
fn test_zero_multiple_file() {
    new_ucmd!()
        .arg("-z")
        .arg("alice_in_wonderland.txt")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_is_fixture("zero_multiple_file.expected");
}

#[test]
fn test_zero_single_file() {
    new_ucmd!()
        .arg("--zero")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .stdout_is_fixture("zero_single_file.expected");
}

// The `read_error` case needs Unix to pass a directory as stdin.
#[rstest]
#[case::missing("missing", "No such file or directory")]
#[case::directory("dir", "Is a directory")]
#[cfg_attr(unix, case::read_error("-", "Is a directory"))]
fn test_zero_flushes_stdout_before_error(#[case] bad: &str, #[case] msg: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "hi\n");
    at.write("b", "hello\n");
    at.mkdir("dir");
    if bad == "-" {
        ucmd.set_stdin(std::fs::File::open(at.plus("dir")).unwrap());
    }

    ucmd.args(&["-z", "a", bad, "b"])
        .stderr_to_stdout()
        .fails_with_code(1)
        .stdout_is_bytes(format!(
            "1479881546 3 a\0cksum: {bad}: {msg}\n3015617425 6 b\0"
        ));
}

#[test]
fn test_check_trailing_space_fails() {
    // If a checksum line has trailing spaces after the digest,
    // it shall be considered improperly formatted.

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("foo", "foo-content\n");
    at.write(
        "CHECKSUM",
        "SHA1 (foo) = 058ab38dd3603703b3a7063cf95dc51a4286b6fe    \n",
    );

    scene
        .ucmd()
        .arg("--check")
        .arg("CHECKSUM")
        .fails()
        .no_stdout()
        .stderr_contains("CHECKSUM: no properly formatted checksum lines found");
}

/// Regroup tests related to the handling of non-utf-8 content
/// in checksum files.
/// These tests are excluded from Windows because it does not provide any safe
/// conversion between `OsString` and byte sequences for non-utf-8 strings.
mod check_encoding {

    // This test should pass on linux and macos.
    #[cfg(not(windows))]
    #[uutests::wasip2_ignore(OsStringRequiresUtf8)]
    #[test]
    fn test_check_non_utf8_comment() {
        use super::*;
        let hashes =
        b"MD5 (empty) = 1B2M2Y8AsgTpgAmY7PhCfg==\n\
        # Comment with a non utf8 char: >>\xff<<\n\
        SHA256 (empty) = 47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=\n\
        BLAKE2b (empty) = eGoC90IBWQPGxv2FJVLScpEvR0DhWEdhiobiF/cfVBnSXhAxr+5YUxOJZESTTrBLkDpoWxRIt1XVb3Aa/pvizg==\n"
    ;

        let (at, mut cmd) = at_and_ucmd!();

        at.touch("empty");
        at.write_bytes("check", hashes);

        cmd.arg("--check")
            .arg("check")
            .succeeds()
            .stdout_is("empty: OK\nempty: OK\nempty: OK\n")
            .no_stderr();
    }

    // This test should pass on linux. Windows and macos will fail to
    // create a file which name contains '\xff'.
    #[cfg(target_os = "linux")]
    #[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
    #[test]
    fn test_check_non_utf8_filename() {
        use super::*;
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let filename: OsString = OsStringExt::from_vec(b"funky\xffname".to_vec());
        at.touch(filename);

        // Checksum match
        at.write_bytes("check",
            b"SHA256 (funky\xffname) = e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\n");
        scene
            .ucmd()
            .arg("--check")
            .arg("check")
            .succeeds()
            .stdout_is_bytes(b"'funky'$'\\377''name': OK\n")
            .no_stderr();

        // Checksum mismatch
        at.write_bytes("check",
            b"SHA256 (funky\xffname) = ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff\n");
        scene
            .ucmd()
            .arg("--check")
            .arg("check")
            .fails()
            .stdout_is_bytes(b"'funky'$'\\377''name': FAILED\n")
            .stderr_contains("1 computed checksum did NOT match");

        // file not found
        at.write_bytes("check",
            b"SHA256 (flakey\xffname) = ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff\n");
        scene
            .ucmd()
            .arg("--check")
            .arg("check")
            .fails()
            .stdout_is_bytes(b"'flakey'$'\\377''name': FAILED open or read\n")
            .stderr_contains("1 listed file could not be read");
    }

    #[cfg(target_os = "linux")]
    #[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
    #[test]
    fn test_quoting_in_stderr() {
        use super::*;
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

        let (at, mut cmd) = at_and_ucmd!();

        at.mkdir(<OsStr as OsStrExt>::from_bytes(b"FFF\xffDIR"));
        at.write_bytes(
            "check",
            b"SHA256 (FFF\xffFFF) = 29953405eaa3dcc41c37d1621d55b6a47eee93e05613e439e73295029740b10c\nSHA256 (FFF\xffDIR) = 29953405eaa3dcc41c37d1621d55b6a47eee93e05613e439e73295029740b10c\n",
        );

        cmd.arg("-c")
            .arg("check")
            .fails_with_code(1)
            .stdout_contains_bytes(b"'FFF'$'\\377''FFF': FAILED open or read")
            .stdout_contains_bytes(b"'FFF'$'\\377''DIR': FAILED open or read")
            .stderr_contains("'FFF'$'\\377''FFF': No such file or directory")
            .stderr_contains("'FFF'$'\\377''DIR': Is a directory");
    }
}

#[test]
fn test_check_blake_length_guess() {
    let correct_lines = [
        // Correct: The length is not explicit, but the checksum's size
        // matches the default parameter.
        "BLAKE2b (foo.dat) = ca002330e69d3e6b84a46a56a6533fd79d51d97a3bb7cad6c2ff43b354185d6dc1e723fb3db4ae0737e120378424c714bb982d9dc5bbd7a0ab318240ddd18f8d",
        // Correct: The length is explicitly given, and the checksum's size
        // matches the length.
        "BLAKE2b-512 (foo.dat) = ca002330e69d3e6b84a46a56a6533fd79d51d97a3bb7cad6c2ff43b354185d6dc1e723fb3db4ae0737e120378424c714bb982d9dc5bbd7a0ab318240ddd18f8d",
        // Correct: the checksum size is not default but
        // the length is explicitly given.
        "BLAKE2b-48 (foo.dat) = 171cdfdf84ed",
    ];
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("foo.dat", "foo");

    for line in correct_lines {
        at.write("foo.sums", line);
        scene
            .ucmd()
            .arg("--check")
            .arg("foo.sums")
            .succeeds()
            .stdout_is("foo.dat: OK\n");
    }

    // Incorrect lines

    // This is incorrect because the algorithm provides no length,
    // and the checksum length is not default.
    let incorrect = "BLAKE2b (foo.dat) = 171cdfdf84ed";
    at.write("foo.sums", incorrect);
    scene
        .ucmd()
        .arg("--check")
        .arg("foo.sums")
        .fails()
        .stderr_contains("foo.sums: no properly formatted checksum lines found");

    // This is incorrect because the length hint provided doesn't match the
    // checksum length.
    let length_mismatch = "BLAKE2b-8 (foo.dat) = 171cdfdf84ed";
    at.write("foo.sums", length_mismatch);
    scene
        .ucmd()
        .arg("--check")
        .arg("foo.sums")
        .fails()
        .stderr_contains("foo.sums: no properly formatted checksum lines found");

    // In this case, validation should fail because even though the checksum
    // length matches the hint, it is above BLAKE2b's max (512).
    let too_long = "BLAKE2b-520 (/dev/null) = 0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000";
    at.write("foo.sums", too_long);
    scene
        .ucmd()
        .arg("--check")
        .arg("foo.sums")
        .fails()
        .stderr_contains("foo.sums: no properly formatted checksum lines found");
}

#[test]
fn test_check_confusing_base64() {
    let cksum = "BLAKE2b-48 (foo.dat) = fc1f97C4";

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("foo.dat", "esq");
    at.write("foo.sums", cksum);

    scene
        .ucmd()
        .arg("--check")
        .arg("foo.sums")
        .succeeds()
        .stdout_is("foo.dat: OK\n");
}

/// This test checks that when a file contains several checksum lines
/// with different encoding, the decoding still works.
#[test]
fn test_check_mix_hex_base64() {
    let b64 = "BLAKE2b-128 (foo1.dat) = BBNuJPhdRwRlw9tm5Y7VbA==";
    let hex = "BLAKE2b-128 (foo2.dat) = 04136e24f85d470465c3db66e58ed56c";

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("foo1.dat", "foo");
    at.write("foo2.dat", "foo");

    at.write("hex_b64", &format!("{hex}\n{b64}"));
    at.write("b64_hex", &format!("{b64}\n{hex}"));

    scene
        .ucmd()
        .arg("--check")
        .arg("hex_b64")
        .succeeds()
        .stdout_only("foo2.dat: OK\nfoo1.dat: OK\n");

    scene
        .ucmd()
        .arg("--check")
        .arg("b64_hex")
        .succeeds()
        .stdout_only("foo1.dat: OK\nfoo2.dat: OK\n");
}

/// This test ensures that an improperly formatted base64 checksum in a file
/// does not interrupt the processing of next lines.
#[test]
fn test_check_incorrectly_formatted_checksum_keeps_processing_b64() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("f");

    let good_ck = "MD5 (f) = 1B2M2Y8AsgTpgAmY7PhCfg=="; // OK
    let bad_ck = "MD5 (f) = 1B2M2Y8AsgTpgAmY7PhCfg="; // Missing last '='

    // Good then Bad
    scene
        .ucmd()
        .arg("--check")
        .pipe_in([good_ck, bad_ck].join("\n").as_bytes().to_vec())
        .succeeds()
        .stdout_contains("f: OK")
        .stderr_contains("cksum: WARNING: 1 line is improperly formatted");

    // Bad then Good
    scene
        .ucmd()
        .arg("--check")
        .pipe_in([bad_ck, good_ck].join("\n").as_bytes().to_vec())
        .succeeds()
        .stdout_contains("f: OK")
        .stderr_contains("cksum: WARNING: 1 line is improperly formatted");
}

/// This test ensures that an improperly formatted hexadecimal checksum in a
/// file does not interrupt the processing of next lines.
#[test]
fn test_check_incorrectly_formatted_checksum_keeps_processing_hex() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("f");

    let good_ck = "MD5 (f) = d41d8cd98f00b204e9800998ecf8427e"; // OK
    let bad_ck = "MD5 (f) = d41d8cd98f00b204e9800998ecf8427"; // Missing last

    // Good then Bad
    scene
        .ucmd()
        .arg("--check")
        .pipe_in([good_ck, bad_ck].join("\n").as_bytes().to_vec())
        .succeeds()
        .stdout_contains("f: OK")
        .stderr_contains("cksum: WARNING: 1 line is improperly formatted");

    // Bad then Good
    scene
        .ucmd()
        .arg("--check")
        .pipe_in([bad_ck, good_ck].join("\n").as_bytes().to_vec())
        .succeeds()
        .stdout_contains("f: OK")
        .stderr_contains("cksum: WARNING: 1 line is improperly formatted");
}

/// Tests for cksum with base64 output encoding.
mod cksum_base64_encoding {
    use super::*;
    use uutests::util::log_info;

    const PAIRS: [(&str, &str); 12] = [
        ("sysv", "0 0 f"),
        ("bsd", "00000     0 f"),
        ("crc", "4294967295 0 f"),
        ("crc32b", "0 0 f"),
        ("md5", "1B2M2Y8AsgTpgAmY7PhCfg=="),
        ("sha1", "2jmj7l5rSw0yVb/vlWAYkK/YBwk="),
        ("sha224", "0UoCjCo6K8lHYQK7KII0xBWisB+CjqYqxbPkLw=="),
        ("sha256", "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="),
        (
            "sha384",
            "OLBgp1GsljhM2TJ+sbHjaiH9txEUvgdDTAzHv2P24donTt6/529l+9Ua0vFImLlb",
        ),
        (
            "sha512",
            "z4PhNX7vuL3xVChQ1m2AB9Yg5AULVxXcg/SpIdNs6c5H0NE8XYXysP+DGNKHfuwvY7kxvUdBeoGlODJ6+SfaPg==",
        ),
        (
            "blake2b",
            "eGoC90IBWQPGxv2FJVLScpEvR0DhWEdhiobiF/cfVBnSXhAxr+5YUxOJZESTTrBLkDpoWxRIt1XVb3Aa/pvizg==",
        ),
        ("sm3", "GrIdg1XPoX+OYRlIMegajyK+yMco/vt0ftA161CCqis="),
    ];

    fn make_scene() -> TestScenario {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.touch("f");

        scene
    }

    fn output_format(algo: &str, digest: &str) -> String {
        if ["sysv", "bsd", "crc", "crc32b"].contains(&algo) {
            digest.to_string()
        } else {
            format!("{} (f) = {digest}", algo.to_uppercase()).replace("BLAKE2B", "BLAKE2b")
        }
    }

    #[test]
    fn test_cksum_base64_generating() {
        // Ensure that each algorithm works with `--base64`.
        let scene = make_scene();

        for (algo, digest) in PAIRS {
            log_info("ALGORITHM", algo);
            scene
                .ucmd()
                .arg("--base64")
                .arg("-a")
                .arg(algo)
                .arg("f")
                .succeeds()
                .stdout_only(format!("{}\n", output_format(algo, digest)));
        }
    }

    #[test]
    fn test_cksum_base64_verify() {
        // For each algorithm that accepts `--check`,
        // ensure that it works with base64 digests.
        let scene = make_scene();

        for (algo, digest) in PAIRS {
            if ["sysv", "bsd", "crc", "crc32b"].contains(&algo) {
                // These algorithms do not accept `--check`
                scene
                    .ucmd()
                    .arg("--check")
                    .arg("-a")
                    .arg(algo)
                    .fails()
                    .stderr_only(
                        "cksum: --check is not supported with --algorithm={bsd,sysv,crc,crc32b}\n",
                    );
                continue;
            }

            let line = output_format(algo, digest);
            scene
                .ucmd()
                .arg("--check")
                .arg("--strict")
                .pipe_in(line)
                .succeeds()
                .stdout_only("f: OK\n");
        }
    }

    #[test]
    fn test_cksum_base64_verify_truncated_eq1() {
        // For digests ending with '=', ensure `--check` fails if '=' is removed.
        let scene = make_scene();

        for (algo, digest) in PAIRS {
            if !digest.ends_with('=') {
                continue;
            }

            let mut line = output_format(algo, digest);
            if line.ends_with('=') {
                line.pop();
            }

            log_info(format!("ALGORITHM: {algo}, STDIN: '{line}'"), "");
            scene
                .ucmd()
                .arg("--check")
                .pipe_in(line)
                .fails()
                .no_stdout()
                .stderr_contains("no properly formatted checksum lines found");
        }
    }

    #[test]
    fn test_cksum_base64_verify_truncated_eq2() {
        // For digests ending with '==',
        // ensure `--check` fails if '==' is removed.
        let scene = make_scene();

        for (algo, digest) in PAIRS {
            if !digest.ends_with("==") {
                continue;
            }

            let line = output_format(algo, digest);
            let line = line.trim_end_matches("==");

            log_info(format!("ALGORITHM: {algo}, STDIN: '{line}'"), "");
            scene
                .ucmd()
                .arg("--check")
                .pipe_in(line)
                .fails()
                .no_stdout()
                .stderr_contains("no properly formatted checksum lines found");
        }
    }
}

/// Tests for cksum with base64 output encoding (untagged mode).
mod cksum_base64_untagged_encoding {
    use super::*;

    macro_rules! decl_sha_test {
        ($id:ident, $algo:literal, $len:expr) => {
            mod $id {
                use super::*;

                #[test]
                fn check_length_guess() {
                    let ts = TestScenario::new(util_name!());
                    let at = &ts.fixtures;

                    at.write("inp", "test input\n");

                    let compute = ts
                        .ucmd()
                        .arg("-a")
                        .arg($algo)
                        .arg("-l")
                        .arg(stringify!($len))
                        .arg("--base64")
                        .arg("--untagged")
                        .arg("inp")
                        .succeeds();

                    at.write_bytes("check", compute.stdout());

                    ts.ucmd()
                        .arg("-a")
                        .arg($algo)
                        .arg("--check")
                        .arg("check")
                        .succeeds()
                        .stdout_only("inp: OK\n");

                    at.write("check", "  inp");

                    ts.ucmd()
                        .arg("-a")
                        .arg($algo)
                        .arg("check")
                        .fails()
                        .stderr_contains(concat!(
                            "--algorithm=",
                            $algo,
                            " requires specifying --length"
                        ));
                }
            }
        };
    }

    decl_sha_test!(sha2_224, "sha2", 224);
    decl_sha_test!(sha2_256, "sha2", 256);
    decl_sha_test!(sha2_384, "sha2", 384);
    decl_sha_test!(sha2_512, "sha2", 512);
    decl_sha_test!(sha3_224, "sha3", 224);
    decl_sha_test!(sha3_256, "sha3", 256);
    decl_sha_test!(sha3_384, "sha3", 384);
    decl_sha_test!(sha3_512, "sha3", 512);

    macro_rules! decl_blake_test {
        ($id:ident, $len:expr) => {
            mod $id {
                use super::*;

                #[test]
                fn check_length_guess() {
                    let ts = TestScenario::new(util_name!());
                    let at = &ts.fixtures;

                    at.write("inp", "test input\n");

                    let compute = ts
                        .ucmd()
                        .arg("-a")
                        .arg("blake2b")
                        .arg("-l")
                        .arg(stringify!($len))
                        .arg("--base64")
                        .arg("--untagged")
                        .arg("inp")
                        .succeeds();

                    at.write_bytes("check", compute.stdout());

                    ts.ucmd()
                        .arg("-a")
                        .arg("blake2b")
                        .arg("--check")
                        .arg("check")
                        .succeeds()
                        .stdout_only("inp: OK\n");
                }
            }
        };
    }

    decl_blake_test!(blake2b_8, 8);
    decl_blake_test!(blake2b_216, 216);
    decl_blake_test!(blake2b_224, 224);
    decl_blake_test!(blake2b_232, 232);
    decl_blake_test!(blake2b_248, 248);
    decl_blake_test!(blake2b_256, 256);
    decl_blake_test!(blake2b_264, 264);
    decl_blake_test!(blake2b_376, 376);
    decl_blake_test!(blake2b_384, 384);
    decl_blake_test!(blake2b_392, 392);
    decl_blake_test!(blake2b_504, 504);
    decl_blake_test!(blake2b_512, 512);
}
/// Tests for cksum check mode (-c/--check).
mod cksum_check_mode {
    use super::*;

    const INVALID_SUM: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaafdb57c725157cb40b5aee8d937b8351477e";

    fn make_scene() -> TestScenario {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.write("input", "9\n7\n1\n4\n2\n6\n3\n5\n8\n10\n");

        let algos: &[&[&str]] = &[
            &["-a", "sha384"],
            &["-a", "blake2b"],
            &["-a", "blake2b", "-l", "384"],
            &["-a", "sm3"],
        ];

        for args in algos {
            let result = scene.ucmd().args(args).succeeds();
            let stdout = result.stdout();
            at.append_bytes("CHECKSUMS", stdout);
        }

        scene
    }

    fn make_scene_with_comment() -> TestScenario {
        let scene = make_scene();

        scene
            .fixtures
            .append("CHECKSUMS", "# Very important comment\n");

        scene
    }

    fn make_scene_with_invalid_line() -> TestScenario {
        let scene = make_scene_with_comment();

        scene.fixtures.append("CHECKSUMS", "invalid_line\n");

        scene
    }

    #[test]
    fn test_tagged_invalid_length() {
        let (at, mut ucmd) = at_and_ucmd!();

        at.write(
            "sha2-bad-length.sum",
            "SHA2-128 (/dev/null) = 38b060a751ac96384cd9327eb1b1e36a",
        );

        ucmd.arg("--check")
            .arg("sha2-bad-length.sum")
            .fails()
            .stderr_contains("sha2-bad-length.sum: no properly formatted checksum lines found");
    }

    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    #[cfg_attr(not(unix), ignore = "/dev/null is only available on UNIX")]
    fn test_untagged_base64_matching_tag() {
        let (at, mut ucmd) = at_and_ucmd!();

        at.write("tag-prefix.sum", "SHA1+++++++++++++++++++++++=  /dev/null");

        ucmd.arg("--check")
            .arg("-a")
            .arg("sha1")
            .arg("tag-prefix.sum")
            .fails()
            .stderr_contains("WARNING: 1 computed checksum did NOT match");
    }

    #[test]
    #[cfg_attr(windows, ignore = "Awkward filename is not supported on windows")]
    fn test_awkward_filename() {
        let ts = TestScenario::new(util_name!());
        let at = &ts.fixtures;

        let awkward_file = "abc (f) = abc";

        at.touch(awkward_file);

        let result = ts.ucmd().arg("-a").arg("sha1").arg(awkward_file).succeeds();

        at.write_bytes("tag-awkward.sum", result.stdout());

        ts.ucmd().arg("-c").arg("tag-awkward.sum").succeeds();
    }

    #[test]
    fn test_signed_checksums() {
        let ts = TestScenario::new(util_name!());
        let at = &ts.fixtures;

        let filename = "test_file";
        at.touch(filename);

        let checksum_result = ts.ucmd().arg("-a").arg("sha256").arg(filename).succeeds();
        let valid_checksum_line = checksum_result.stdout_str().trim();

        let signed_content = format!(
            "-----BEGIN PGP SIGNED MESSAGE-----\n\
             Hash: SHA256\n\
             \n\
             # This is a comment that should be ignored\n\
             {valid_checksum_line}\n\
             -----BEGIN PGP SIGNATURE-----\n\
             \n\
             xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n\
             xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n\
             =PlaceHolder\n\
             -----END PGP SIGNATURE-----"
        );

        at.write("signed_CHECKSUMS", &signed_content);

        ts.ucmd().arg("--check").arg("signed_CHECKSUMS").succeeds();
    }

    #[test]
    fn test_check_individual_digests_in_mixed_file() {
        let scene = make_scene();

        scene
            .ucmd()
            .arg("--check")
            .arg("-a")
            .arg("sm3")
            .arg("CHECKSUMS")
            .succeeds();
    }

    #[test]
    fn test_check_against_older_non_hex_formats() {
        let scene = make_scene();

        scene
            .ucmd()
            .arg("-c")
            .arg("-a")
            .arg("crc")
            .arg("CHECKSUMS")
            .fails();

        let crc_cmd = scene.ucmd().arg("-a").arg("crc").arg("input").succeeds();
        let crc_cmd_out = crc_cmd.stdout();
        scene.fixtures.write_bytes("CHECKSUMS.crc", crc_cmd_out);

        scene.ucmd().arg("-c").arg("CHECKSUMS.crc").fails();
    }

    #[test]
    fn test_status() {
        let scene = make_scene();

        scene
            .ucmd()
            .arg("--status")
            .arg("--check")
            .arg("CHECKSUMS")
            .succeeds()
            .no_output();
    }

    #[test]
    fn test_status_with_comment() {
        let scene = make_scene_with_comment();

        scene
            .ucmd()
            .arg("--status")
            .arg("--check")
            .arg("CHECKSUMS")
            .succeeds()
            .no_output();
    }

    #[test]
    fn test_check_strict() {
        let scene = make_scene_with_invalid_line();

        // without strict, succeeds
        scene
            .ucmd()
            .arg("--check")
            .arg("CHECKSUMS")
            .succeeds()
            .stderr_contains("1 line is improperly formatted");

        // with strict, fails
        scene
            .ucmd()
            .arg("--strict")
            .arg("--check")
            .arg("CHECKSUMS")
            .fails()
            .stderr_contains("1 line is improperly formatted");
    }

    fn make_scene_with_two_invalid_lines() -> TestScenario {
        let scene = make_scene_with_comment();

        scene
            .fixtures
            .append("CHECKSUMS", "invalid_line\ninvalid_line\n");

        scene
    }

    #[test]
    fn test_check_strict_plural_checks() {
        let scene = make_scene_with_two_invalid_lines();

        scene
            .ucmd()
            .arg("--strict")
            .arg("--check")
            .arg("CHECKSUMS")
            .fails()
            .stderr_contains("2 lines are improperly formatted");
    }

    fn make_scene_with_incorrect_checksum() -> TestScenario {
        let scene = make_scene_with_two_invalid_lines();

        scene
            .fixtures
            .append("CHECKSUMS", &format!("SM3 (input) = {INVALID_SUM}\n"));

        scene
    }

    #[test]
    fn test_check_with_incorrect_checksum() {
        let scene = make_scene_with_incorrect_checksum();

        scene
            .ucmd()
            .arg("--check")
            .arg("CHECKSUMS")
            .fails()
            .stdout_contains("input: FAILED")
            .stderr_contains("1 computed checksum did NOT match");

        // also fails with strict
        scene
            .ucmd()
            .arg("--strict")
            .arg("--check")
            .arg("CHECKSUMS")
            .fails()
            .stdout_contains("input: FAILED")
            .stderr_contains("1 computed checksum did NOT match");
    }

    #[test]
    fn test_status_with_errors() {
        let scene = make_scene_with_incorrect_checksum();

        scene
            .ucmd()
            .arg("--status")
            .arg("--check")
            .arg("CHECKSUMS")
            .fails()
            .no_output();
    }

    #[test]
    fn test_status_with_directory() {
        let scene = make_scene();
        scene.fixtures.mkdir("dir");
        scene
            .fixtures
            .write("CHECKSUMS2", &format!("SM3 (dir) = {INVALID_SUM}\n"));

        #[cfg(not(windows))]
        let err_msg = "cksum: dir: Is a directory\n";
        #[cfg(windows)]
        let err_msg = "cksum: dir: Permission denied\n";

        scene
            .ucmd()
            .arg("--check")
            .arg("--status")
            .arg("CHECKSUMS2")
            .fails_with_code(1)
            .stderr_only(err_msg);
    }

    #[test]
    fn test_check_with_non_existing_file() {
        let scene = make_scene();
        scene
            .fixtures
            .write("CHECKSUMS2", &format!("SM3 (input2) = {INVALID_SUM}\n"));

        scene
            .ucmd()
            .arg("--check")
            .arg("--status")
            .arg("CHECKSUMS2")
            .fails_with_code(1)
            .stderr_only("cksum: input2: No such file or directory\n");

        scene
            .ucmd()
            .arg("--check")
            .arg("--quiet")
            .arg("CHECKSUMS2")
            .fails_with_code(1)
            .stdout_contains("input2: FAILED open or read")
            .stderr_contains("input2: No such file or directory");

        scene
            .ucmd()
            .arg("--check")
            .arg("CHECKSUMS2")
            .fails()
            .stdout_contains("input2: FAILED open or read")
            .stderr_contains("1 listed file could not be read");

        // also fails with strict
        scene
            .ucmd()
            .arg("--strict")
            .arg("--check")
            .arg("CHECKSUMS2")
            .fails()
            .stdout_contains("input2: FAILED open or read")
            .stderr_contains("1 listed file could not be read");
    }

    fn make_scene_with_another_improperly_formatted() -> TestScenario {
        let scene = make_scene_with_incorrect_checksum();

        scene.fixtures.append(
            "CHECKSUMS",
            &format!("BLAKE2b (missing-file) = {INVALID_SUM}\n"),
        );

        scene
    }

    #[test]
    fn test_warn() {
        let scene = make_scene_with_another_improperly_formatted();

        scene
            .ucmd()
            .arg("--warn")
            .arg("--check")
            .arg("CHECKSUMS")
            .fails()
            .stderr_contains("CHECKSUMS: 6: improperly formatted SM3 checksum line")
            .stderr_contains("CHECKSUMS: 9: improperly formatted BLAKE2b checksum line");
    }

    #[test]
    fn test_warn_malformed_line_before_first_tagged_checksum() {
        let ts = TestScenario::new(util_name!());
        let at = &ts.fixtures;

        at.touch("empty");
        at.write(
            "CHECKSUMS",
            "invalid line\nMD5 (empty) = d41d8cd98f00b204e9800998ecf8427e\ninvalid line\n",
        );

        ts.ucmd()
            .arg("--warn")
            .arg("--check")
            .arg("CHECKSUMS")
            .succeeds()
            .stdout_contains("empty: OK")
            .stderr_contains("CHECKSUMS: 1: improperly formatted CRC checksum line")
            .stderr_contains("CHECKSUMS: 3: improperly formatted MD5 checksum line")
            .stderr_contains("WARNING: 2 lines are improperly formatted");
    }

    fn make_scene_with_checksum_missing() -> TestScenario {
        let scene = make_scene_with_another_improperly_formatted();

        scene.fixtures.write(
            "CHECKSUMS-missing",
            &format!("SM3 (nonexistent) = {INVALID_SUM}\n"),
        );

        scene
    }

    #[test]
    fn test_ignore_missing() {
        let scene = make_scene_with_checksum_missing();

        scene
            .ucmd()
            .arg("--ignore-missing")
            .arg("--check")
            .arg("CHECKSUMS-missing")
            .fails()
            .stdout_does_not_contain("nonexistent: No such file or directory")
            .stdout_does_not_contain("nonexistent: FAILED open or read")
            .stderr_contains("CHECKSUMS-missing: no file was verified");
    }

    #[test]
    fn test_ignore_missing_stdin() {
        let scene = make_scene_with_checksum_missing();

        scene
            .ucmd()
            .arg("--ignore-missing")
            .arg("--check")
            .pipe_in_fixture("CHECKSUMS-missing")
            .fails()
            .no_stdout()
            .stderr_contains("'standard input': no file was verified");
    }

    #[test]
    fn test_status_and_warn() {
        let scene = make_scene_with_checksum_missing();

        // --status before --warn
        scene
            .ucmd()
            .arg("--status")
            .arg("--warn")
            .arg("--check")
            .arg("CHECKSUMS")
            .fails()
            .stderr_contains("CHECKSUMS: 9: improperly formatted BLAKE2b checksum line")
            .stderr_contains("WARNING: 3 lines are improperly formatted")
            .stderr_contains("WARNING: 1 computed checksum did NOT match");

        // --warn before --status (status hides the results)
        scene
            .ucmd()
            .arg("--warn")
            .arg("--status")
            .arg("--check")
            .arg("CHECKSUMS")
            .fails()
            .stderr_does_not_contain("CHECKSUMS: 9: improperly formatted BLAKE2b checksum line")
            .stderr_does_not_contain("WARNING: 3 lines are improperly formatted")
            .stderr_does_not_contain("WARNING: 1 computed checksum did NOT match");
    }

    #[test]
    fn test_status_and_ignore_missing() {
        let scene = make_scene_with_checksum_missing();

        scene
            .ucmd()
            .arg("--status")
            .arg("--ignore-missing")
            .arg("--check")
            .arg("CHECKSUMS")
            .fails()
            .no_output();
    }

    #[test]
    fn test_status_warn_and_ignore_missing() {
        let scene = make_scene_with_checksum_missing();

        scene
            .ucmd()
            .arg("--status")
            .arg("--warn")
            .arg("--ignore-missing")
            .arg("--check")
            .arg("CHECKSUMS-missing")
            .fails()
            .stderr_contains("CHECKSUMS-missing: no file was verified")
            .stdout_does_not_contain("nonexistent: No such file or directory");
    }

    #[test]
    fn test_check_several_files_dont_exist() {
        let scene = make_scene();

        scene
            .ucmd()
            .arg("--check")
            .arg("non-existing-1")
            .arg("non-existing-2")
            .fails()
            .stderr_contains("non-existing-1: No such file or directory")
            .stderr_contains("non-existing-2: No such file or directory");
    }

    #[test]
    fn test_check_several_files_empty() {
        let scene = make_scene();
        scene.fixtures.touch("empty-1");
        scene.fixtures.touch("empty-2");

        scene
            .ucmd()
            .arg("--check")
            .arg("empty-1")
            .arg("empty-2")
            .fails()
            .stderr_contains("empty-1: no properly formatted checksum lines found")
            .stderr_contains("empty-2: no properly formatted checksum lines found");
    }
}

/// The tests in this module check the behavior of cksum when given different
/// checksum formats and algorithms in the same file, while specifying an
/// algorithm on CLI or not.
mod format_mix {
    use super::*;

    // First line is algo-based, second one is not
    const INPUT_ALGO_NON_ALGO: &str = "\
        BLAKE2b (bar) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce\n\
        786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce  foo";

    // First line is non algo-based, second one is
    const INPUT_NON_ALGO_ALGO: &str = "\
        786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce  foo\n\
        BLAKE2b (bar) = 786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce";

    /// Make a simple scene with foo and bar empty files
    fn make_scene() -> TestScenario {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.touch("foo");
        at.touch("bar");

        scene
    }

    #[test]
    fn test_check_cli_algo_non_algo() {
        let scene = make_scene();
        scene
            .ucmd()
            .arg("--check")
            .arg("--algo=blake2b")
            .pipe_in(INPUT_ALGO_NON_ALGO)
            .succeeds()
            .stdout_contains("bar: OK\nfoo: OK")
            .no_stderr();
    }

    #[test]
    fn test_check_cli_non_algo_algo() {
        let scene = make_scene();
        scene
            .ucmd()
            .arg("--check")
            .arg("--algo=blake2b")
            .pipe_in(INPUT_NON_ALGO_ALGO)
            .succeeds()
            .stdout_contains("foo: OK\nbar: OK")
            .no_stderr();
    }

    #[test]
    fn test_check_algo_non_algo() {
        let scene = make_scene();
        scene
            .ucmd()
            .arg("--check")
            .pipe_in(INPUT_ALGO_NON_ALGO)
            .succeeds()
            .stdout_contains("bar: OK")
            .stderr_contains("cksum: WARNING: 1 line is improperly formatted");
    }

    #[test]
    fn test_check_non_algo_algo() {
        let scene = make_scene();
        scene
            .ucmd()
            .arg("--check")
            .pipe_in(INPUT_NON_ALGO_ALGO)
            .succeeds()
            .stdout_contains("bar: OK")
            .stderr_contains("cksum: WARNING: 1 line is improperly formatted");
    }
}

mod debug_flag {
    use super::*;

    #[uutests::wasi_ignore(HostSystemStateDiffers)]
    #[test]
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    fn test_debug_flag() {
        // Test with default CRC algorithm - should output CPU feature detection
        new_ucmd!()
            .arg("--debug")
            .arg("lorem_ipsum.txt")
            .succeeds()
            .stdout_is_fixture("crc_single_file.expected")
            .stderr_contains("avx512")
            .stderr_contains("avx2")
            .stderr_contains("pclmul");

        // Test with MD5 algorithm - CPU detection should be same regardless of algorithm
        new_ucmd!()
            .arg("--debug")
            .arg("-a")
            .arg("md5")
            .arg("lorem_ipsum.txt")
            .succeeds()
            .stdout_is_fixture("md5_single_file.expected")
            .stderr_contains("avx512")
            .stderr_contains("avx2")
            .stderr_contains("pclmul");

        // Test with stdin - CPU detection should appear once
        new_ucmd!()
            .arg("--debug")
            .pipe_in("test")
            .succeeds()
            .stderr_contains("avx512")
            .stderr_contains("avx2")
            .stderr_contains("pclmul");

        // Test with multiple files - CPU detection should appear once, not per file
        new_ucmd!()
            .arg("--debug")
            .arg("lorem_ipsum.txt")
            .arg("alice_in_wonderland.txt")
            .succeeds()
            .stdout_is_fixture("crc_multiple_files.expected")
            .stderr_str_check(|stderr| {
                // Verify CPU detection happens only once by checking the count of each feature line
                let avx512_count = stderr
                    .lines()
                    .filter(|line| line.contains("avx512"))
                    .count();
                let avx2_count = stderr.lines().filter(|line| line.contains("avx2")).count();
                let pclmul_count = stderr
                    .lines()
                    .filter(|line| line.contains("pclmul"))
                    .count();

                avx512_count == 1 && avx2_count == 1 && pclmul_count == 1
            });
    }

    #[uutests::wasi_ignore(HostSystemStateDiffers)]
    #[test]
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    fn test_debug_with_algorithms() {
        // Test with SHA256 - CPU detection should be same regardless of algorithm
        new_ucmd!()
            .arg("--debug")
            .arg("-a")
            .arg("sha256")
            .arg("lorem_ipsum.txt")
            .succeeds()
            .stderr_contains("avx512")
            .stderr_contains("avx2")
            .stderr_contains("pclmul");

        // Test with BLAKE2b default length
        new_ucmd!()
            .arg("--debug")
            .arg("-a")
            .arg("blake2b")
            .arg("lorem_ipsum.txt")
            .succeeds()
            .stderr_contains("avx512")
            .stderr_contains("avx2")
            .stderr_contains("pclmul");

        // Test with BLAKE2b custom length
        new_ucmd!()
            .arg("--debug")
            .arg("-a")
            .arg("blake2b")
            .arg("--length")
            .arg("256")
            .arg("lorem_ipsum.txt")
            .succeeds()
            .stderr_contains("avx512")
            .stderr_contains("avx2")
            .stderr_contains("pclmul");

        // Test with SHA1
        new_ucmd!()
            .arg("--debug")
            .arg("-a")
            .arg("sha1")
            .arg("lorem_ipsum.txt")
            .succeeds()
            .stderr_contains("avx512")
            .stderr_contains("avx2")
            .stderr_contains("pclmul");
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    #[uutests::wasi_ignore(HostSystemStateDiffers)]
    #[test]
    fn test_debug_with_glibc_tunables() {
        if is_x86_feature_detected!("avx2") {
            for (tunables, expected) in [
                ("glibc.cpu.hwcaps=-AVX2", "cksum: avx2 support not detected"), // correctly disabling AVX2
                (
                    "glibc.cpu.hwcaps=-avx2",
                    "cksum: using avx2 hardware support",
                ), // lowercase invalidates AVX2 disabling
                (
                    "glibc.cpu.hwcaps=-AVX2:glibc.cpu.hwcaps=-AVX512F",
                    "cksum: using avx2 hardware support",
                ), // last wins
                (
                    "glibc.cpu.hwcaps=-AVX2 ",
                    "cksum: using avx2 hardware support",
                ), // trailing spaces invalidate AVX2 disabling
                (
                    "glibc.cpu.hwcaps= -AVX2",
                    "cksum: using avx2 hardware support",
                ), // leading spaces invalidate AVX2 disabling
                (
                    "glibc.cpu.hwcaps=-AVX2:x=y=z",
                    "cksum: using avx2 hardware support",
                ), // glibc ignores the whole variable
                (
                    "x:glibc.cpu.hwcaps=-AVX2",
                    "cksum: avx2 support not detected",
                ), // glibc skips a setting without '=' before the last one
            ] {
                new_ucmd!()
                    .arg("--debug")
                    .arg("lorem_ipsum.txt")
                    .env("GLIBC_TUNABLES", tunables)
                    .succeeds()
                    .stderr_contains(expected);
            }
        }

        if is_x86_feature_detected!("avx") && is_x86_feature_detected!("pclmulqdq") {
            new_ucmd!()
                .arg("--debug")
                .arg("lorem_ipsum.txt")
                .env("GLIBC_TUNABLES", "glibc.cpu.hwcaps=-AVX")
                .succeeds()
                .stderr_contains("cksum: pclmul support not detected");
        }
    }

    #[uutests::wasi_ignore(HostSystemStateDiffers)]
    #[test]
    #[cfg(target_arch = "aarch64")]
    fn test_debug_flag_aarch64() {
        // The vmull path needs PMULL. ASIMD alone is not enough.
        let expected = if std::arch::is_aarch64_feature_detected!("pmull") {
            "cksum: using vmull hardware support\n"
        } else {
            "cksum: vmull support not detected\n"
        };
        new_ucmd!()
            .arg("--debug")
            .arg("lorem_ipsum.txt")
            .succeeds()
            .stdout_is_fixture("crc_single_file.expected")
            .stderr_is(expected);
    }

    #[test]
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
    fn test_debug_flag_no_hardware_features() {
        new_ucmd!()
            .arg("--debug")
            .arg("lorem_ipsum.txt")
            .succeeds()
            .stdout_is_fixture("crc_single_file.expected")
            .no_stderr();
    }
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(all(target_os = "linux", not(target_env = "musl")))]
fn test_check_file_with_io_error() {
    // /proc/self/mem causes EIO when read without proper seeking
    new_ucmd!()
        .arg("-a")
        .arg("md5")
        .arg("--check")
        .pipe_in("d8e8fca2dc0f896fd7cb4cb0031ba249  /proc/self/mem\n")
        .fails()
        .stderr_contains("Input/output error")
        .stdout_contains("FAILED open or read");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(all(target_os = "linux", not(target_env = "musl")))]
fn test_check_checkfile_with_io_error() {
    // /proc/self/mem causes EIO when read without proper seeking
    new_ucmd!()
        .arg("-a")
        .arg("md5")
        .arg("--check")
        .arg("/proc/self/mem")
        .fails()
        .stderr_contains("/proc/self/mem: read error")
        .no_stdout();
}

#[uutests::wasi_ignore(ErrnoMessageMismatch)]
#[test]
#[cfg(unix)]
fn test_check_continues_after_checkfile_read_error() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("f");
    at.mkdir("d");
    at.write("sums", "d41d8cd98f00b204e9800998ecf8427e  f\n");

    // A directory gives a read error. cksum still checks the list after it.
    ucmd.args(&["-a", "md5", "--check", "d", "sums"])
        .fails_with_code(1)
        .stdout_is("f: OK\n")
        .stderr_is("cksum: d: read error\n");
}

#[test]
#[cfg(unix)]
fn test_check_stdin_read_error_names_standard_input() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("d");

    // A directory as stdin gives a read error.
    ucmd.args(&["-a", "md5", "--check"])
        .set_stdin(std::fs::File::open(at.plus("d")).unwrap())
        .fails_with_code(1)
        .stderr_only("cksum: 'standard input': read error\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
// Since Android 10, bionic opens /dev/null on a closed stdin.
#[cfg_attr(not(target_os = "android"), case::closed("<&-"))]
#[case::write_only("0>/dev/null")]
fn test_unreadable_stdin(
    #[case] redirect: &str,
    #[values("-a md5", "--raw -a md5", "-a crc", "-a bsd -")] args: &str,
) {
    let scene = TestScenario::new(util_name!());
    scene
        .cmd("sh")
        .args(&["-c", &format!("exec \"$0\" cksum {args} {redirect}")])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("cksum: -: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_unreadable_stdin_does_not_stop_next_file() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("empty", "");
    scene
        .cmd("sh")
        .args(&[
            "-c",
            r#"exec "$0" cksum -a md5 --untagged - empty 0>/dev/null"#,
        ])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stdout_is("d41d8cd98f00b204e9800998ecf8427e  empty\n")
        .stderr_is("cksum: -: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_check_list_from_unreadable_stdin() {
    let scene = TestScenario::new(util_name!());
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" cksum -a md5 --check 0>/dev/null"#])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("cksum: 'standard input': read error\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_check_unreadable_stdin_is_not_ok() {
    let scene = TestScenario::new(util_name!());
    scene
        .fixtures
        .write("sums", "d41d8cd98f00b204e9800998ecf8427e  -\n");
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" cksum -a md5 --check sums 0>/dev/null"#])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stdout_is("-: FAILED open or read\n")
        .stderr_is(
            "cksum: -: Bad file descriptor\n\
             cksum: WARNING: 1 listed file could not be read\n",
        );
}

#[rstest]
#[case::default_length(
    &[],
    "ac8549b2861a151896ab721bd29d7a20c1a3d1f75b31266f786f20d963fb0fdf"
)]
#[case::pass_default_length(
    &["-l", "256"],
    "ac8549b2861a151896ab721bd29d7a20c1a3d1f75b31266f786f20d963fb0fdf"
)]
#[case::smaller_length(
    &["-l", "128"],
    "ac8549b2861a151896ab721bd29d7a20"
)]
#[case::bigger_length(
    &["-l", "264"],
    "ac8549b2861a151896ab721bd29d7a20c1a3d1f75b31266f786f20d963fb0fdfc2"
)]
#[case::length_0(
    &["-l", "0"],
    "ac8549b2861a151896ab721bd29d7a20c1a3d1f75b31266f786f20d963fb0fdf"
)]
#[case::length_1(
    &["-l", "1"],
    "00"
)]
#[case::length_2(
    &["-l", "2"],
    "00"
)]
#[case::length_3(
    &["-l", "3"],
    "04"
)]
#[case::length_4(
    &["-l", "4"],
    "0c"
)]
#[case::length_5(
    &["-l", "5"],
    "0c"
)]
#[case::length_6(
    &["-l", "6"],
    "2c"
)]
#[case::length_7(
    &["-l", "7"],
    "2c"
)]
#[case::length_8(
    &["-l", "8"],
    "ac"
)]
fn test_shake128(#[case] args: &[&str], #[case] expected: &str) {
    let bit_len = if args.is_empty() || args[1] == "0" {
        "256"
    } else {
        args[1]
    };

    new_ucmd!()
        .arg("-a")
        .arg("shake128")
        .args(args)
        .pipe_in("xxx")
        .succeeds()
        .stdout_only(format!("SHAKE128-{bit_len} (-) = {expected}\n"));
}

#[rstest]
#[case::default_length(
    &[],
    "2fa631503c3ea5fe85131dbfa24805185474740e6dcb5f2a64f69d932bcb55f7b24958f3e3c4cc0e71f1fe6f054cd3fb28b9efb62b4f8f3fbe6d50d90f5c6eba"
)]
#[case::pass_default_length(
    &["-l", "512"],
    "2fa631503c3ea5fe85131dbfa24805185474740e6dcb5f2a64f69d932bcb55f7b24958f3e3c4cc0e71f1fe6f054cd3fb28b9efb62b4f8f3fbe6d50d90f5c6eba"
)]
#[case::smaller_length(
    &["-l", "128"],
    "2fa631503c3ea5fe85131dbfa2480518"
)]
#[case::bigger_length(
    &["-l", "1024"],
    "2fa631503c3ea5fe85131dbfa24805185474740e6dcb5f2a64f69d932bcb55f7b24958f3e3c4cc0e71f1fe6f054cd3fb28b9efb62b4f8f3fbe6d50d90f5c6eba18783d25f8b36d92b8607f016352b5c405945a7859a8339201728f680647324d1b8ea93a01d2ef965dadf4a1bee3ff044ed2b4bd95e4311f5e3f2cd5bae0b7c6"
)]
#[case::length_0(
    &["-l", "0"],
    "2fa631503c3ea5fe85131dbfa24805185474740e6dcb5f2a64f69d932bcb55f7b24958f3e3c4cc0e71f1fe6f054cd3fb28b9efb62b4f8f3fbe6d50d90f5c6eba"
)]
#[case::length_1(
    &["-l", "1"],
    "01"
)]
#[case::length_2(
    &["-l", "2"],
    "03"
)]
#[case::length_3(
    &["-l", "3"],
    "07"
)]
#[case::length_4(
    &["-l", "4"],
    "0f"
)]
#[case::length_5(
    &["-l", "5"],
    "0f"
)]
#[case::length_6(
    &["-l", "6"],
    "2f"
)]
#[case::length_7(
    &["-l", "7"],
    "2f"
)]
#[case::length_8(
    &["-l", "8"],
    "2f"
)]
fn test_shake256(#[case] args: &[&str], #[case] expected: &str) {
    let bit_len = if args.is_empty() || args[1] == "0" {
        "512"
    } else {
        args[1]
    };

    new_ucmd!()
        .arg("-a")
        .arg("shake256")
        .args(args)
        .pipe_in("xxx")
        .succeeds()
        .stdout_only(format!("SHAKE256-{bit_len} (-) = {expected}\n"));
}

#[test]
fn test_check_shake128_no_length() {
    const INPUT_SHAKE128_CORRECT_LEN: &str =
        "SHAKE128 (bar) = ac8549b2861a151896ab721bd29d7a20c1a3d1f75b31266f786f20d963fb0fdf";
    const INPUT_SHAKE128_WRONG_LEN: &str = "SHAKE128 (bar) = ac8549b2861a151896ab721bd29d7a20";

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("bar", "xxx");

    scene
        .ucmd()
        .arg("-a")
        .arg("shake128")
        .arg("-c")
        .pipe_in(INPUT_SHAKE128_CORRECT_LEN)
        .succeeds();

    scene
        .ucmd()
        .arg("-a")
        .arg("shake128")
        .arg("-c")
        .pipe_in(INPUT_SHAKE128_WRONG_LEN)
        .fails()
        .stderr_only("cksum: 'standard input': no properly formatted checksum lines found\n");
}

#[test]
fn test_check_shake256_no_length() {
    const INPUT_SHAKE256_CORRECT_LEN: &str = "SHAKE256 (bar) = 2fa631503c3ea5fe85131dbfa24805185474740e6dcb5f2a64f69d932bcb55f7b24958f3e3c4cc0e71f1fe6f054cd3fb28b9efb62b4f8f3fbe6d50d90f5c6eba";
    const INPUT_SHAKE256_WRONG_LEN: &str =
        "SHAKE256 (bar) = 2fa631503c3ea5fe85131dbfa24805185474740e6dcb5f2a64f69d932bcb55f7";

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("bar", "xxx");

    scene
        .ucmd()
        .arg("-c")
        .pipe_in(INPUT_SHAKE256_CORRECT_LEN)
        .succeeds();

    scene
        .ucmd()
        .arg("-c")
        .pipe_in(INPUT_SHAKE256_WRONG_LEN)
        .fails()
        .stderr_only("cksum: 'standard input': no properly formatted checksum lines found\n");
}

#[test]
fn test_shake_extremely_large_length_does_not_abort() {
    // Regression test for #12869: an absurdly large `--length` used to
    // trigger an unguarded allocation that aborts the process instead of
    // returning a normal error.
    new_ucmd!()
        .args(&[
            "--algorithm",
            "shake128",
            "--length",
            "10011111117721172727",
        ])
        .pipe_in("")
        .fails();
}

#[template]
#[rstest]
#[case::no_length(
    b"foo",
    "04e0bb39f30b1a3feb89f536c93be15055482df748674b00d26e5a75777702e9",
    None
)]
#[case(
    b"foo",
    "04e0bb39f30b1a3feb89f536c93be15055482df748674b00d26e5a75777702e9",
    Some(0)
)]
#[case(
    b"foo",
    "04e0bb39f30b1a3feb89f536c93be15055482df748674b00d26e5a75777702e9",
    Some(256)
)]
#[case(
    b"foo",
    "04e0bb39f30b1a3feb89f536c93be15055482df748674b00d26e5a75777702e9791074b7511b59d31c71c62f5a745689fa6c",
    Some(400)
)]
#[case(b"foo", "04e0bb39f3", Some(40))]
#[case(b"foo", "04e0", Some(16))]
#[case(b"foo", "04", Some(8))]
fn test_blake3(#[case] input: &[u8], #[case] expected: &str, #[case] length: Option<usize>) {}

#[apply(test_blake3)]
fn test_compute_blake3(
    #[case] input: &[u8],
    #[case] expected: &str,
    #[case] length: Option<usize>,
) {
    let length_args: &[String] = if let Some(len) = length {
        &["-l".into(), len.to_string()]
    } else {
        &[]
    };

    new_ucmd!()
        .arg("-a")
        .arg("blake3")
        .args(length_args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(format!(
            "BLAKE3{} (-) = {expected}\n",
            match length {
                Some(0) | None => "-256".into(),
                Some(i) => format!("-{i}"),
            }
        ));

    // with --untagged
    new_ucmd!()
        .arg("-a")
        .arg("blake3")
        .arg("--untagged")
        .args(length_args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(format!("{expected}  -\n"));
}

#[apply(test_blake3)]
fn test_check_blake3_tagged(
    #[case] input: &[u8],
    #[case] digest: &str,
    #[case] opt_len: Option<usize>,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("FILE", input);

    let len = match opt_len {
        Some(0) => "-256".into(),
        Some(i) => format!("-{i}"),
        None => String::new(),
    };

    let tagged = format!("BLAKE3{len} (FILE) = {digest}");

    ucmd.arg("-c")
        .arg("-a")
        .arg("blake3")
        .pipe_in(tagged)
        .succeeds()
        .stdout_only("FILE: OK\n");
}

#[apply(test_blake3)]
#[allow(clippy::used_underscore_binding)]
fn test_check_blake3_untagged(
    #[case] input: &[u8],
    #[case] digest: &str,
    #[case] _opt_len: Option<usize>,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("FILE", input);

    let untagged = format!("{digest} FILE");

    ucmd.arg("-c")
        .arg("-a")
        .arg("blake3")
        .pipe_in(untagged)
        .succeeds()
        .stdout_only("FILE: OK\n");
}

#[template]
#[rstest]
// Empty input values are the reference vectors published with xxHash.
#[case(b"", "2d06800538d394c2", None)]
#[case(b"", "2d06800538d394c2", Some(64))]
#[case(b"", "99aa06d3014798d86001c324468d497f", Some(128))]
#[case(b"uutils", "d74cd76b0cd5897d", Some(0))]
#[case(b"uutils", "fec64465337c13d347ff579db36c6c4f", Some(128))]
fn test_xxh3(#[case] input: &[u8], #[case] expected: &str, #[case] length: Option<usize>) {}

fn xxh3_tag(length: Option<usize>) -> &'static str {
    match length {
        Some(128) => "XXH3-128",
        _ => "XXH3-64",
    }
}

#[apply(test_xxh3)]
fn test_compute_xxh3(#[case] input: &[u8], #[case] expected: &str, #[case] length: Option<usize>) {
    let length_args: Vec<String> = length.map_or(vec![], |len| vec!["-l".into(), len.to_string()]);

    new_ucmd!()
        .args(&["-a", "xxh3"])
        .args(&length_args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(format!("{} (-) = {expected}\n", xxh3_tag(length)));

    new_ucmd!()
        .args(&["-a", "xxh3", "--untagged"])
        .args(&length_args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(format!("{expected}  -\n"));
}

#[apply(test_xxh3)]
fn test_check_xxh3(#[case] input: &[u8], #[case] digest: &str, #[case] length: Option<usize>) {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write_bytes("in.bin", input);

    // The tagged line carries the algorithm, so no -a is needed.
    scene
        .ucmd()
        .arg("--check")
        .pipe_in(format!("{} (in.bin) = {digest}\n", xxh3_tag(length)))
        .succeeds()
        .stdout_only("in.bin: OK\n");

    // An untagged line gets its length from the digest size.
    scene
        .ucmd()
        .args(&["--check", "-a", "xxh3"])
        .pipe_in(format!("{digest}  in.bin\n"))
        .succeeds()
        .stdout_only("in.bin: OK\n");
}

#[test]
fn test_xxh3_base64_roundtrip() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("data", "uutils");
    at.write("sums", "XXH3-128 (data) = /sZEZTN8E9NH/1eds2xsTw==\n");
    ucmd.args(&["--check", "sums"])
        .succeeds()
        .stdout_only("data: OK\n");
}

#[rstest]
#[case("32")]
#[case("256")]
fn test_xxh3_invalid_length(#[case] length: &str) {
    new_ucmd!()
        .env("LC_ALL", "C")
        .args(&["-a", "xxh3", "-l", length])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("cksum: digest length for 'XXH3' must be 64 or 128\n");
}

#[test]
fn test_check_xxh3_unsupported_length_is_improperly_formatted() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("data", "uutils");
    ucmd.arg("--check")
        .pipe_in("XXH3-96 (data) = 000000000000000000000000\n")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("no properly formatted checksum lines found");
}

#[test]
fn test_help() {
    let result = new_ucmd!().env("LC_ALL", "C").arg("--help").succeeds();
    result
        .stdout_contains("multiple of 8 for blake2b")
        .stdout_contains("384, or 512 for sha2")
        .stdout_contains("64 or 128 for xxh3");
    for algo in ["crc32b", "sha3", "sm3", "xxh3"] {
        result.stdout_contains(format!("- {algo}: only available through cksum"));
    }
}

#[test]
fn test_locale_aware_error_filename_escaping() {
    // 'Ã' is valid UTF-8, invalid ASCII.
    let filename = "file_Ã";

    // The character is valid and not escaped in UTF-8
    new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .arg(filename)
        .fails_with_code(1)
        .stderr_is("cksum: file_Ã: No such file or directory\n");

    // In C locale, non-ASCII bytes are escaped
    new_ucmd!()
        .env("LC_ALL", "C")
        .arg(filename)
        .fails_with_code(1)
        .stderr_is("cksum: 'file_'$'\\303\\203': No such file or directory\n");

    // Same with a directory error
    let dirname = "dir_Ã";
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir(dirname);
    ucmd.env("LC_ALL", "C")
        .arg(dirname)
        .fails_with_code(1)
        .stderr_is("cksum: 'dir_'$'\\303\\203': Is a directory\n");

    // A parenthesis is escaped in any case.
    for locale in ["C", "en_US.UTF-8"] {
        new_ucmd!()
            .env("LC_ALL", locale)
            .arg("file_x(y")
            .fails_with_code(1)
            .stderr_is("cksum: 'file_x(y': No such file or directory\n");
    }
}

#[test]
#[cfg(not(windows))]
fn test_numeric_looking_directory_names_are_kept_verbatim() {
    // Names such as "007" or "1e3" must not be reformatted as numbers
    // in error messages.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("007");
    at.mkdir("1e3");
    ucmd.args(&["007", "1e3"])
        .fails_with_code(1)
        .stderr_is("cksum: 007: Is a directory\ncksum: 1e3: Is a directory\n");
}

#[test]
fn test_check_improperly_formatted_line_does_not_select_format() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // The listed files were replaced, their genuine content is kept under the
    // same names with a leading space.
    for f in ["a", "c"] {
        at.write(f, "tampered\n");
        at.write(format!(" {f}"), &format!("{f}\n"));
    }
    at.write(
        "check.md5sum",
        "2024 release\n\
        60b725f10c9c85c70d97880dfe8191b3  a\n\
        2cd6ee2c70b0bde53fbe6cac3c8b8bb1  c\n",
    );
    scene
        .ucmd()
        .arg("--check")
        .arg("--algorithm=md5")
        .arg("check.md5sum")
        .fails_with_code(1)
        .stdout_is("a: FAILED\nc: FAILED\n")
        .stderr_contains("1 line is improperly formatted")
        .stderr_contains("2 computed checksums did NOT match");

    at.write("a", "a\n");
    at.write(
        "check_single_space.md5sum",
        "Checksums  for release\n\
        60b725f10c9c85c70d97880dfe8191b3 a\n",
    );
    scene
        .ucmd()
        .arg("--check")
        .arg("--algorithm=md5")
        .arg("check_single_space.md5sum")
        .succeeds()
        .stdout_is("a: OK\n")
        .stderr_contains("1 line is improperly formatted");
}

#[cfg(unix)]
#[test]
#[ignore = "file names must be quoted when stdout is a terminal"]
fn test_terminal_output_quotes_names() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("my file.txt");
    let md5 = "d41d8cd98f00b204e9800998ecf8427e";
    for (args, style, expected) in [
        (
            &["-a", "md5"][..],
            None,
            format!("MD5 ('my file.txt') = {md5}\r\n"),
        ),
        (
            &["-a", "md5", "--untagged"][..],
            None,
            format!("{md5}  'my file.txt'\r\n"),
        ),
        (
            &["-a", "md5"][..],
            Some("c"),
            format!("MD5 (\"my file.txt\") = {md5}\r\n"),
        ),
    ] {
        let mut cmd = scene.ucmd();
        if let Some(style) = style {
            cmd.env("QUOTING_STYLE", style);
        }
        cmd.args(args)
            .arg("my file.txt")
            .terminal_simulation(true)
            .succeeds()
            .stdout_only(expected);
    }
}

#[cfg(feature = "json")]
#[rstest]
#[case::crc("crc")]
#[case::sysv("sysv")]
fn test_json_legacy_sum(#[case] algorithm: &str) {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("pebble", &"granite ".repeat(300));
    let text = scene
        .ucmd()
        .args(&["-a", algorithm, "pebble"])
        .succeeds()
        .stdout_move_str();
    let (checksum, blocks) = text.split_once(' ').unwrap();
    let blocks = blocks.split_whitespace().next().unwrap();
    scene
        .ucmd()
        .args(&["-a", algorithm, "--output-format=json", "pebble"])
        .succeeds()
        .stdout_only(format!(
            "[{{\"filename\":\"pebble\",\"checksum\":{checksum},\"blocks\":{blocks}}}]\n"
        ));
}

#[cfg(feature = "json")]
#[rstest]
#[case::hex(&[], "\"hash\":\"9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08\"")]
#[case::base64(&["--base64"], "\"hash\":\"n4bQgYhMfWWaL+qgxVrQFaO/TxsrC4Is0V1sFbDwCgg=\"")]
fn test_json_digest(#[case] args: &[&str], #[case] hash: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("word", "test");
    ucmd.args(&["-a", "sha256", "--output-format=json", "word", "missing"])
        .args(args)
        .fails_with_code(1)
        .stdout_is(format!("[{{\"filename\":\"word\",{hash}}}]\n"))
        .stderr_contains("missing");
}

#[cfg(feature = "json")]
#[test]
fn test_json_conflicts_with_raw() {
    new_ucmd!()
        .args(&["-a", "sha256", "--raw", "--output-format=json"])
        .fails_with_code(1)
        .stderr_contains("cannot be used with");
}

#[cfg(all(unix, feature = "json"))]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_json_unreadable_stdin() {
    let scene = TestScenario::new(util_name!());
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" cksum --output-format=json 0>/dev/null"#])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stdout_is("[]\n")
        .stderr_is("cksum: -: Bad file descriptor\n");
}
