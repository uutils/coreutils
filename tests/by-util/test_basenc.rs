// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (encodings) lsbf msbf
// spell-checker:ignore autopad MFRGG MFRGGZDF abcdeabc baddecode CPNMUO

use rstest::rstest;
use uutests::{at_and_ucmd, new_ucmd};

#[test]
fn test_decode_preserves_output_before_invalid_byte() {
    for (encoding, encoded, expected) in [
        ("--base64", "YWJjZGU=", "abcde"),
        ("--base64url", "YWJjZGU=", "abcde"),
        ("--base32", "MFRGGZDF", "abcde"),
        ("--base32hex", "C5H66P35", "abcde"),
        ("--base16", "6162636465", "abcde"),
        ("--base2msbf", "011000010110001001100011", "abc"),
        ("--base2lsbf", "100001100100011011000110", "abc"),
        ("--z85", "ze16jx(mMb", "missing!"),
    ] {
        for from_file in [false, true] {
            let (at, mut ucmd) = at_and_ucmd!();
            let input = format!("{encoded}~");
            ucmd.args(&[encoding, "--decode"]);
            if from_file {
                at.write("input", &input);
                ucmd.arg("input");
            } else {
                ucmd.pipe_in(input.as_str());
            }
            ucmd.fails_with_code(1)
                .stdout_is(expected)
                .stderr_is("basenc: invalid input\n");
        }
    }
}

#[test]
fn test_decode_preserves_output_before_incomplete_quantum() {
    for (encoding, input, expected) in [
        ("--z85", "ze16jx(mMba", "missing!"),
        ("--base16", "6162636", "abc"),
        ("--base2msbf", "0110000101100010011000111", "abc"),
    ] {
        new_ucmd!()
            .args(&[encoding, "--decode"])
            .pipe_in(input)
            .fails_with_code(1)
            .stdout_is(expected)
            .stderr_is("basenc: invalid input\n");
    }
}

#[test]
fn test_decode_preserves_output_before_invalid_quantum() {
    new_ucmd!()
        .args(&["--z85", "--decode"])
        .pipe_in("ze16jx(mMb#####")
        .fails_with_code(1)
        .stdout_is("missing!")
        .stderr_is("basenc: invalid input\n");
}

#[test]
fn test_decode_preserves_output_across_batches() {
    for tail in ["a", "~"] {
        new_ucmd!()
            .args(&["--z85", "--decode"])
            .pipe_in(format!("{}{tail}", "ze16jx(mMb".repeat(600)))
            .fails_with_code(1)
            .stdout_is("missing!".repeat(600))
            .stderr_is("basenc: invalid input\n");
    }
}

#[test]
fn test_base64url_preserves_prefix_before_standard_alphabet() {
    for input in ["YQ==+", "YQ==/", "YQ==~+"] {
        new_ucmd!()
            .args(&["--base64url", "--decode"])
            .pipe_in(input)
            .fails_with_code(1)
            .stdout_is("a")
            .stderr_is("basenc: invalid input\n");
        new_ucmd!()
            .args(&["--base64url", "--decode", "--ignore-garbage"])
            .pipe_in(input)
            .succeeds()
            .stdout_only("a");
    }
}

#[test]
fn test_decode_preserves_bytes_before_invalid_padding_or_trailing_bits() {
    for (encoding, input, expected) in [
        ("--base64", "YQ=Z", "a"),
        ("--base64", "YWJ", "ab"),
        ("--base64url", "YQ=Z", "a"),
        ("--base64url", "YWJ", "ab"),
        ("--base64url", "Q-", "C"),
        ("--base32", "MZ======", "f"),
        ("--base32hex", "CP======", "f"),
    ] {
        new_ucmd!()
            .args(&[encoding, "--decode"])
            .pipe_in(input)
            .fails_with_code(1)
            .stdout_is(expected)
            .stderr_is("basenc: invalid input\n");
    }
}

#[test]
fn test_version() {
    new_ucmd!()
        .arg("--version")
        .succeeds()
        .no_stderr()
        .stdout_is(format!("basenc {}\n", uucore::crate_version!()));
}

#[test]
fn test_z85_not_padded_decode() {
    // The z85 crate deviates from the standard in some cases; we have to catch those
    new_ucmd!()
        .args(&["--z85", "-d"])
        .pipe_in("##########")
        .fails()
        .stderr_only("basenc: invalid input\n");
}

#[test]
fn test_z85_not_padded_encode() {
    // The z85 crate deviates from the standard in some cases; we have to catch those
    new_ucmd!()
        .args(&["--z85"])
        .pipe_in("123")
        .fails()
        .stderr_only("basenc: invalid input (length must be multiple of 4 characters)\n");
}

#[test]
fn test_invalid_input() {
    let cmd = new_ucmd!().args(&["--base32", "."]).fails();
    if cfg!(windows) {
        cmd.stderr_only("basenc: .: Permission denied\n");
    } else if std::env::var("UUTESTS_WASM_RUNNER").is_ok() {
        // wasi-libc may report a different error string than the host libc
        cmd.stderr_contains("basenc: read error:");
    } else {
        cmd.stderr_only("basenc: read error: Is a directory\n");
    }
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed(r#"exec "$0" basenc --base64 - <&-"#)]
#[case::write_only(r#"exec "$0" basenc --base58 0>/dev/null"#)]
fn test_unreadable_stdin(#[case] command: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", command])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("basenc: read error: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_file_with_closed_stdin() {
    let (at, scene) = uutests::at_and_ts!();
    at.write("input", "abc");
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" basenc --base16 input <&-"#])
        .arg(&scene.bin_path)
        .succeeds()
        .stdout_only("616263\n");
}

#[rstest]
#[case::base64(&["--base64"], "to>be?", "dG8+YmU/\n")]
#[case::base64_decode(&["--base64", "-d"], "dG8+YmU/", "to>be?")]
#[case::base64url(&["--base64url"], "to>be?", "dG8-YmU_\n")]
#[case::base64url_decode(&["--base64url", "-d"], "dG8-YmU_", "to>be?")]
#[case::base64url_encode_padded(&["--base64url"], "to>be", "dG8-YmU=\n")]
#[case::base64url_decode_unpadded(&["--base64url", "-d"], "Pz8", "??")]
#[case::base64url_decode_unpadded_tail(&["--base64url", "-d"], "dG8-YmU_YQ", "to>be?a")]
#[case::base64url_decode_concatenated(&["--base64url", "-d"], "Pz8=Pz8", "????")]
#[case::base64url_decode_ignore_garbage(&["--base64url", "-d", "-i"], "P+z8/", "??")]
#[case::base64url_decode_ignore_garbage_concatenated(&["--base64url", "-d", "-i"], "Pz8=+Pz8", "????")]
#[case::base32_autopad_short_quantum(&["--base32", "--decode"], "MFRGG", "abc")]
#[case::base32_autopad_multiline_stream(&["--base32", "--decode"], "MFRGGZDF\nMFRGG", "abcdeabc")]
#[case::base32hex_autopad_short_quantum(&["--base32hex", "--decode"], "C5H66", "abc")]
#[case::base16(&["--base16"], "Hello, World!", "48656C6C6F2C20576F726C6421\n")]
#[case::base16_decode(&["--base16", "-d"], "48656C6C6F2C20576F726C6421", "Hello, World!")]
#[case::base16_decode_lowercase(&["--base16", "-d"], "48656c6c6f2c20576f726c6421", "Hello, World!")]
#[case::base16_decode_and_ignore_garbage_lowercase(&["--base16", "-d", "-i"], "48656c6c6f2c20576f726c6421", "Hello, World!")]
#[case::base2msbf(&["--base2msbf"], "msbf", "01101101011100110110001001100110\n")]
#[case::base2msbf_decode(&["--base2msbf", "-d"], "01101101011100110110001001100110", "msbf")]
#[case::base2lsbf(&["--base2lsbf"], "lsbf", "00110110110011100100011001100110\n")]
#[case::base2lsbf_decode(&["--base2lsbf", "-d"], "00110110110011100100011001100110", "lsbf")]
#[case::z85_decode(&["--z85", "-d"], "nm=QNz.92jz/PV8", "Hello, World")]
#[case::base58(&["--base58"], "Hello, World!", "72k1xXWG59fYdzSNoA\n")]
#[case::base58_decode(&["--base58", "-d"], "72k1xXWG59fYdzSNoA", "Hello, World!")]
#[case::choose_last_encoding_base2lsbf(&["--base64url", "--base16", "--base2msbf", "--base32", "--base64", "--z85", "--base32hex", "--base2lsbf"], "lsbf", "00110110110011100100011001100110\n")]
#[case::choose_last_encoding_base58(&["--base64", "--base32", "--base16", "--z85", "--base58"], "Hello!", "d3yC1LKr\n")]
fn test_basenc_stdin(#[case] args: &[&str], #[case] input: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_base64url_decode_rejects_standard_alphabet() {
    new_ucmd!()
        .args(&["--base64url", "-d"])
        .pipe_in("dG8+YmU/")
        .fails_with_code(1)
        .stdout_is("to")
        .stderr_is("basenc: invalid input\n");
}

#[test]
fn test_base32() {
    new_ucmd!()
        .arg("--base32")
        .pipe_in("nice>base?")
        .succeeds()
        .stdout_only("NZUWGZJ6MJQXGZJ7\n"); // spell-checker:disable-line
}

#[test]
fn test_base32_decode() {
    new_ucmd!()
        .args(&["--base32", "-d"])
        .pipe_in("NZUWGZJ6MJQXGZJ7") // spell-checker:disable-line
        .succeeds()
        .stdout_only("nice>base?");
}

#[test]
fn test_base32hex() {
    new_ucmd!()
        .arg("--base32hex")
        .pipe_in("nice>base?")
        .succeeds()
        .stdout_only("DPKM6P9UC9GN6P9V\n"); // spell-checker:disable-line
}

#[test]
fn test_base32hex_decode() {
    new_ucmd!()
        .args(&["--base32hex", "-d"])
        .pipe_in("DPKM6P9UC9GN6P9V") // spell-checker:disable-line
        .succeeds()
        .stdout_only("nice>base?");
}

#[test]
fn test_base32_baddecode_keeps_prefix() {
    new_ucmd!()
        .args(&["--base32", "--decode"])
        .pipe_in("MFRGGZDF=")
        .fails()
        .stdout_is("abcde")
        .stderr_is("basenc: invalid input\n");
}

#[test]
fn test_base32hex_rejects_trailing_garbage() {
    new_ucmd!()
        .args(&["--base32hex", "-d"])
        .pipe_in("VNC0FKD5W")
        .fails()
        .stdout_is_bytes(b"\xFD\xD8\x07\xD1\xA5")
        .stderr_is("basenc: invalid input\n");
}

#[test]
fn test_base32hex_truncated_block_keeps_prefix() {
    new_ucmd!()
        .args(&["--base32hex", "-d"])
        .pipe_in("CPNMUO")
        .fails()
        .stdout_is_bytes(b"foo")
        .stderr_is("basenc: invalid input\n");
}

// This test fails if the Base16 output buffer is not explicitly flushed.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_base16_write_error_is_reported() {
    new_ucmd!()
        .arg("--base16")
        .pipe_in("Hello, World!")
        .set_stdout(std::fs::File::create("/dev/full").unwrap())
        .fails()
        .stderr_is("basenc: No space left on device\n");
}

#[test]
fn test_base58_large_file_no_chunking() {
    // Regression test: base58 must process entire input as one big integer,
    // not in 1024-byte chunks. This test ensures files >1024 bytes work correctly.
    let (at, mut ucmd) = at_and_ucmd!();
    let filename = "large_file.txt";

    // spell-checker:disable
    let input = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(50);
    // spell-checker:enable
    at.write(filename, &input);

    let result = ucmd.arg("--base58").arg(filename).succeeds();
    let encoded = result.stdout_str();

    // Verify the output ends with the expected suffix (matches GNU basenc output)
    // spell-checker:disable
    assert!(
        encoded
            .trim_end()
            .ends_with("ZNRRacEnhrY83ZEYkpwWVZNFK5DFRasr\nw693NsNGtiQ9fYAj")
    );
    // spell-checker:enable
}

#[test]
fn test_base58_decode_large_input_round_trip() {
    // Decoding must not cut the input into 1024-digit chunks either.
    // spell-checker:disable
    let input = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(50);
    // spell-checker:enable
    let encoded = new_ucmd!()
        .arg("--base58")
        .pipe_in(input.clone())
        .succeeds()
        .stdout_move_str();
    assert!(encoded.len() > 1024);

    new_ucmd!()
        .args(&["--base58", "-d"])
        .pipe_in(encoded)
        .succeeds()
        .stdout_is(input);
}

#[test]
fn test_base58_round_trip_large_binary_with_leading_zeros() {
    let mut input = vec![0u8; 3];
    input.extend((0..40_000u32).map(|i| (i * 89 + 41) as u8));
    let encoded = new_ucmd!()
        .args(&["--base58", "-w0"])
        .pipe_in(input.clone())
        .succeeds()
        .stdout_move_str();
    // One '1' per leading zero byte, and no more.
    assert!(encoded.starts_with("111") && !encoded.starts_with("1111"));

    new_ucmd!()
        .args(&["--base58", "-d"])
        .pipe_in(encoded)
        .succeeds()
        .stdout_is_bytes(input);
}

#[test]
fn test_choose_last_encoding_base64() {
    new_ucmd!()
        .args(&[
            "--base2msbf",
            "--base2lsbf",
            "--base64url",
            "--base32hex",
            "--base32",
            "--base16",
            "--z85",
            "--base64",
        ])
        .pipe_in("Hello, World!")
        .succeeds()
        .stdout_only("SGVsbG8sIFdvcmxkIQ==\n"); // spell-checker:disable-line
}

#[test]
fn test_base32_decode_repeated() {
    new_ucmd!()
        .args(&[
            "--ignore",
            "--wrap=80",
            "--base32hex",
            "--z85",
            "--ignore",
            "--decode",
            "--z85",
            "--base32",
            "-w",
            "10",
        ])
        .pipe_in("NZUWGZJ6MJQXGZJ7") // spell-checker:disable-line
        .succeeds()
        .stdout_only("nice>base?");
}

// The restriction that input length has to be divisible by 4 only applies to data being encoded with Z85, not to the
// decoding of Z85-encoded data
#[test]
fn test_z85_length_check() {
    new_ucmd!()
        .args(&["--decode", "--z85"])
        // Input has length 10, not divisible by 4
        // spell-checker:disable-next-line
        .pipe_in("f!$Kwh8WxM")
        .succeeds()
        .stdout_only("12345678");
}

#[test]
fn test_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let filename = "file";

    at.write(filename, "foo");

    ucmd.arg(filename)
        .arg("--base64")
        .succeeds()
        .stdout_is("Zm9v\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_file_with_non_utf8_name() {
    use std::os::unix::ffi::OsStringExt;
    let (at, mut ucmd) = at_and_ucmd!();

    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    std::fs::write(at.plus(&filename), b"foo").unwrap();

    ucmd.arg(filename)
        .arg("--base64")
        .succeeds()
        .stdout_is("Zm9v\n");
}
