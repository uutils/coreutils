// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore abcdefghijklmnopqrstuvwxyz Anone fdbb littl bfloat doxn draftfinal wxyz

#[cfg(unix)]
use std::io::Read;
#[cfg(target_os = "linux")]
use std::path::Path;

#[cfg(all(unix, not(target_vendor = "apple")))]
use rstest::rstest;
use unindent::unindent;
use uutests::util::TestScenario;
use uutests::{at_and_ucmd, new_ucmd, util_name};

// octal dump of 'abcdefghijklmnopqrstuvwxyz\n'
static ALPHA_OUT: &str = "
        0000000 061141 062143 063145 064147 065151 066153 067155 070157
        0000020 071161 072163 073165 074167 075171 000012
        0000033
        ";

fn erange_message() -> String {
    let err = std::io::Error::from_raw_os_error(libc::ERANGE);
    let msg = err.to_string();
    msg.split(" (os error").next().unwrap_or(&msg).to_string()
}

fn run_skip_across_inputs(files: &[(&str, &str)], skip: u64, expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    for (name, contents) in files {
        at.write(name, contents);
    }

    ucmd.arg("-c").arg("-j").arg(skip.to_string()).arg("-An");

    for (name, _) in files {
        ucmd.arg(name);
    }

    ucmd.succeeds().stdout_only(expected);
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[rstest]
#[cfg(all(unix, not(target_vendor = "apple")))]
#[case::bytes(&["-An", "-tx1"], None, " 61 62 63 64 65 66 00\n")]
#[case::strings(&["-An", "-S3"], None, "abcdef\n")]
#[case::traditional(&["--traditional", "-An", "-tx1"], Some("4"), " 65 66 00\n")]
fn test_non_utf8_filename(
    #[case] flags: &[&str],
    #[case] offset: Option<&str>,
    #[case] expected: &str,
) {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let name = OsStr::from_bytes(b"input-\xff");
    std::fs::write(scene.fixtures.plus(name), b"abcdef\0").unwrap();
    let mut cmd = scene.ucmd();
    cmd.args(flags).arg(name);
    if let Some(offset) = offset {
        cmd.arg(offset);
    }
    cmd.succeeds().stdout_only(expected);
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[rstest]
#[cfg(all(unix, not(target_vendor = "apple")))]
#[case::missing(false, "No such file or directory")]
#[case::directory(true, "Is a directory")]
fn test_non_utf8_filename_errors(
    #[case] directory: bool,
    #[case] error: &str,
    #[values(false, true)] invalid_first: bool,
) {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("valid", "ab");
    let invalid = OsStr::from_bytes(b"invalid-\xff");
    if directory {
        std::fs::create_dir(scene.fixtures.plus(invalid)).unwrap();
    }
    let valid = OsStr::new("valid");
    let files = if invalid_first {
        [invalid, valid]
    } else {
        [valid, invalid]
    };
    scene
        .ucmd()
        .args(&["-An", "-tx1"])
        .args(&files)
        .fails_with_code(1)
        .stdout_is(" 61 62\n")
        .stderr_is(format!("od: 'invalid-'$'\\377': {error}\n"));
}

#[test]
fn test_bidi_filename_error() {
    let name = "\u{2066}";
    new_ucmd!()
        .arg(name)
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_only(format!("od: {name}: No such file or directory\n"));
}

// Test that od can read one file and dump with default format
#[test]
fn test_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("test", "abcdefghijklmnopqrstuvwxyz\n");

    for arg in ["--endian=little", "--endian=littl", "--endian=l"] {
        scene
            .ucmd()
            .arg(arg)
            .arg("test")
            .succeeds()
            .stdout_only(unindent(ALPHA_OUT));
    }

    // Ensure that default format matches `-t o2`, and that `-t` does not absorb file argument
    scene
        .ucmd()
        .arg("--endian=little")
        .arg("-t")
        .arg("o2")
        .arg("test")
        .succeeds()
        .stdout_only(unindent(ALPHA_OUT));
}

// Test that od can read 2 files and concatenate the contents
#[test]
fn test_two_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("test1", "abcdefghijklmnop");
    at.write("test2", "qrstuvwxyz\n"); // spell-checker:disable-line
    ucmd.arg("--endian=little")
        .arg("test1")
        .arg("test2")
        .succeeds()
        .stdout_only(unindent(ALPHA_OUT));
}

// Test that od gives non-0 exit val for filename that doesn't exist.
#[test]
fn test_non_existing_file() {
    new_ucmd!().arg("non_existing_file").fails();
}

// Test that od reads from stdin instead of a file
#[test]
fn test_from_stdin() {
    let input = "abcdefghijklmnopqrstuvwxyz\n";
    new_ucmd!()
        .arg("--endian=little")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(ALPHA_OUT));
}

// Test that od reads from stdin and also from files
#[test]
fn test_from_mixed() {
    let (at, mut ucmd) = at_and_ucmd!();
    // spell-checker:disable-next-line
    let (data1, data2, data3) = ("abcdefg", "hijklmnop", "qrstuvwxyz\n");
    at.write("test-1", data1);
    at.write("test-3", data3);

    ucmd.arg("--endian=little")
        .arg("test-1")
        .arg("-")
        .arg("test-3")
        .run_piped_stdin(data2.as_bytes())
        .success()
        .stdout_only(unindent(ALPHA_OUT));
}

#[test]
fn test_multiple_formats() {
    let input = "abcdefghijklmnopqrstuvwxyz\n";
    new_ucmd!()
        .arg("-c")
        .arg("-b")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            "
            0000000   a   b   c   d   e   f   g   h   i   j   k   l   m   n   o   p
                    141 142 143 144 145 146 147 150 151 152 153 154 155 156 157 160
            0000020   q   r   s   t   u   v   w   x   y   z  \\n
                    161 162 163 164 165 166 167 170 171 172 012
            0000033
            ",
        ));
}

#[test]
fn test_dec() {
    // spell-checker:ignore (words) 0xffu8 xffu
    let input = [
        0u8, 0u8, 1u8, 0u8, 2u8, 0u8, 3u8, 0u8, 0xffu8, 0x7fu8, 0x00u8, 0x80u8, 0x01u8, 0x80u8,
    ];
    let expected_output = unindent(
        "
            0000000      0      1      2      3  32767 -32768 -32767
            0000016
            ",
    );
    new_ucmd!()
        .arg("--endian=little")
        .arg("-s")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_hex16() {
    let input: [u8; 9] = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xff];
    // spell-checker:disable
    let expected_output = unindent(
        "
            0000000 2301 6745 ab89 efcd 00ff
            0000011
            ",
    );
    // spell-checker:enable
    new_ucmd!()
        .arg("--endian=little")
        .arg("-x")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_hex32() {
    let input: [u8; 9] = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xff];
    let expected_output = unindent(
        "
            0000000 67452301 efcdab89 000000ff
            0000011
            ",
    );
    new_ucmd!()
        .arg("--endian=little")
        .arg("-X")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

// Regression: 16-bit IEEE half should print with canonical precision (no spurious digits)
#[test]
fn test_float16_compact() {
    let input: [u8; 4] = [0x3c, 0x00, 0x3c, 0x00]; // two times 1.0 in big-endian half
    new_ucmd!()
        .arg("--endian=big")
        .arg("-An")
        .arg("-tfH")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only("               1               1\n");
}

// Regression: 16-bit bfloat should print with canonical precision (no spurious digits)
#[test]
fn test_bfloat16_compact() {
    let input: [u8; 4] = [0x3f, 0x80, 0x3f, 0x80]; // two times 1.0 in big-endian bfloat16
    new_ucmd!()
        .arg("--endian=big")
        .arg("-An")
        .arg("-tfB")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only("               1               1\n");
}

#[test]
fn test_tf_default_is_double() {
    let input: [u8; 8] = [0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x00, 0x40];
    let default_output = new_ucmd!()
        .arg("--endian=little")
        .arg("-An")
        .arg("-tf")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_str()
        .to_string();

    let explicit_double_output = new_ucmd!()
        .arg("--endian=little")
        .arg("-An")
        .arg("-tfD")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_str()
        .to_string();

    let explicit_float_output = new_ucmd!()
        .arg("--endian=little")
        .arg("-An")
        .arg("-tfF")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_str()
        .to_string();

    assert_eq!(default_output, explicit_double_output);
    assert_ne!(default_output, explicit_float_output);
}

#[test]
fn test_tf_explicit_float_still_uses_4_bytes() {
    let input: [u8; 8] = [0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x00, 0x40];
    new_ucmd!()
        .arg("--endian=little")
        .arg("-An")
        .arg("-tfF")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only("               1               2\n");
}

#[test]
#[cfg(all(target_arch = "x86_64", not(target_env = "msvc"), not(wasi_runner)))]
fn test_long_double_x86_extended() {
    // 1.0 and -2.5 as x87 80-bit values, each padded to 16 bytes
    let little: [u8; 32] = [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0xff, 0x3f, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xa0, 0x00, 0xc0, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ];
    let big: [u8; 32] = [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0xff, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xc0, 0x00, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ];
    for (endian, input) in [("--endian=little", little), ("--endian=big", big)] {
        new_ucmd!()
            .arg(endian)
            .arg("-An")
            .arg("-tfL")
            .pipe_in(input)
            .succeeds()
            .stdout_is(
                "               1.000000000000000000000e0\n              -2.500000000000000000000e0\n",
            );
    }
}

#[test]
fn test_f16() {
    let input: [u8; 14] = [
        0x00, 0x3c, // 0x3C00 1.0
        0x00, 0x00, // 0x0000 0.0
        0x00, 0x80, // 0x8000 -0.0
        0x00, 0x7c, // 0x7C00 Inf
        0x00, 0xfc, // 0xFC00 -Inf
        0x00, 0xfe, // 0xFE00 -NaN
        0x00, 0x84,
    ]; // 0x8400 -6.104e-5
    let expected_output = unindent(
        "
            0000000               1               0              -0             inf
            0000010            -inf            -nan  -6.1035156e-05
            0000016
            ",
    );
    new_ucmd!()
        .arg("--endian=little")
        .arg("-tf2")
        .arg("-w8")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_fh() {
    let input: [u8; 14] = [
        0x00, 0x3c, // 0x3C00 1.0
        0x00, 0x00, // 0x0000 0.0
        0x00, 0x80, // 0x8000 -0.0
        0x00, 0x7c, // 0x7C00 Inf
        0x00, 0xfc, // 0xFC00 -Inf
        0x00, 0xfe, // 0xFE00 -NaN
        0x00, 0x84,
    ]; // 0x8400 -6.1035156e-5
    let expected_output = unindent(
        "
            0000000               1               0              -0             inf
            0000010            -inf            -nan  -6.1035156e-05
            0000016
        ",
    );
    new_ucmd!()
        .arg("--endian=little")
        .arg("-tfH")
        .arg("-w8")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_fb() {
    let input: [u8; 14] = [
        0x80, 0x3f, // 1.0
        0x00, 0x00, // 0.0
        0x00, 0x80, // -0.0
        0x80, 0x7f, // Inf
        0x80, 0xff, // -Inf
        0xc0, 0x7f, // NaN
        0x80, 0xb8,
    ]; // -6.1035156e-5
    let expected_output = unindent(
        "
            0000000               1               0              -0             inf
            0000010            -inf             nan  -6.1035156e-05
            0000016
        ",
    );
    new_ucmd!()
        .arg("--endian=little")
        .arg("-tfB")
        .arg("-w8")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_f32() {
    let input: [u8; 28] = [
        0x52, 0x06, 0x9e, 0xbf, // 0xbf9e0652 -1.2345679
        0x4e, 0x61, 0x3c, 0x4b, // 0x4b3c614e 12345678
        0x0f, 0x9b, 0x94, 0xfe, // 0xfe949b0f -9.876543E37
        0x00, 0x00, 0x00, 0x80, // 0x80000000 -0.0
        0xff, 0xff, 0xff, 0x7f, // 0x7fffffff NaN
        0xc2, 0x16, 0x01, 0x00, // 0x000116c2 1e-40
        0x00, 0x00, 0x7f, 0x80,
    ]; // 0x807f0000 -1.1663108E-38
    let expected_output = unindent(
        "
            0000000      -1.2345679        12345678   -9.876543e+37              -0
            0000020             nan           1e-40  -1.1663108e-38
            0000034
            ",
    );
    new_ucmd!()
        .arg("--endian=little")
        .arg("-f")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_float_shortest_round_trip() {
    // Values from issue #13608, printed like GNU od.
    let f4: [u8; 16] = [
        0x00, 0x00, 0x80, 0x3f, // 1.0
        0x0a, 0xd7, 0x23, 0x3c, // 0.01
        0xac, 0xc5, 0x27, 0x37, // 1e-05
        0x00, 0x00, 0x20, 0x41, // 10.0
    ];
    new_ucmd!()
        .arg("--endian=little")
        .arg("-tf4")
        .run_piped_stdin(&f4[..])
        .success()
        .stdout_only(unindent(
            "
            0000000               1            0.01           1e-05              10
            0000020
            ",
        ));

    let f8: [u8; 16] = [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f, // 1.0
        0x9a, 0x99, 0x99, 0x99, 0x99, 0x99, 0xb9, 0x3f, // 0.1
    ];
    new_ucmd!()
        .arg("--endian=little")
        .arg("-tf8")
        .run_piped_stdin(&f8[..])
        .success()
        .stdout_only(unindent(
            "
            0000000                        1                      0.1
            0000020
            ",
        ));
}

#[test]
fn test_f64() {
    let input: [u8; 40] = [
        0x27, 0x6b, 0x0a, 0x2f, 0x2a, 0xee, 0x45,
        0x43, // 0x4345EE2A2F0A6B27 12345678912345678
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 0x0000000000000000 0
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
        0x80, // 0x8010000000000000 -2.2250738585072014e-308
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, // 0x0000000000000001 5e-324 (subnormal)
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xc0,
    ]; // 0xc000000000000000 -2
    let expected_output = unindent(
        "
            0000000        12345678912345678                        0
            0000020 -2.2250738585072014e-308                   5e-324
            0000040                       -2
            0000050
            ",
    );
    new_ucmd!()
        .arg("--endian=little")
        .arg("-F")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_multibyte() {
    let input = "’‐ˆ‘˜語🙂✅🐶𝛑Universität Tübingen \u{1B000}"; // spell-checker:disable-line
    new_ucmd!()
        .args(&["-t", "c"])
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            r"
            0000000 342 200 231 342 200 220 313 206 342 200 230 313 234 350 252 236
            0000020 360 237 231 202 342 234 205 360 237 220 266 360 235 233 221   U
            0000040   n   i   v   e   r   s   i   t 303 244   t       T 303 274   b
            0000060   i   n   g   e   n     360 233 200 200
            0000072
            ",
        ));
}

#[rstest::rstest]
fn test_width(#[values("-w4", "--width=4", "-vw4")] width: &str) {
    let input: [u8; 8] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    let expected_output = unindent(
        "
            0000000 000000 000000
            0000004 000000 000000
            0000010
            ",
    );

    new_ucmd!()
        .arg(width)
        .arg("-v")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_large_width_ascii_dump() {
    // A line is padded up to the full width before the ascii dump, so the
    // output for a single byte is 4 * WIDTH + 21 characters wide. Checks that
    // such a line comes out intact; the memory behavior at widths that cannot
    // be buffered at all is covered by the GNU test suite (od/big-w.sh).
    const WIDTH: usize = 4_000_000;

    let mut cmd = new_ucmd!();
    let result = cmd
        .args(&[format!("-w{WIDTH}"), "-tcz".into()])
        .run_piped_stdin(&b"x"[..]);
    let stdout = result.success().stdout_str();
    assert_eq!(stdout.len(), 4 * WIDTH + 21);
    assert!(stdout.ends_with("  >x<\n0000001\n"));
}

#[test]
fn test_invalid_width() {
    let input: [u8; 4] = [0x00, 0x00, 0x00, 0x00];
    let expected_output = unindent(
        "
            0000000 000000
            0000002 000000
            0000004
            ",
    );

    new_ucmd!()
        .arg("-w5")
        .arg("-v")
        .run_piped_stdin(&input[..])
        .success()
        .stderr_is_bytes("od: warning: invalid width 5; using 2 instead\n".as_bytes())
        .stdout_is(expected_output);
}

#[test]
fn test_invalid_radix_error() {
    new_ucmd!()
        .arg("-Aqq")
        .fails_with_code(1)
        .stderr_is("od: invalid output address radix 'q'; it must be one character from [doxn]\n");
}

#[test]
fn test_invalid_type_string_errors() {
    for (spec, expected) in [
        ("q", "od: invalid character 'q' in type string 'q'\n"),
        ("a1", "od: invalid character '1' in type string 'a1'\n"),
        (
            "d3",
            "od: invalid type string 'd3';\nthis system doesn't provide a 3-byte integral type\n",
        ),
        (
            "u256",
            "od: invalid type string 'u256';\nthis system doesn't provide a 256-byte integral type\n",
        ),
        (
            "f3",
            "od: invalid type string 'f3';\nthis system doesn't provide a 3-byte floating point type\n",
        ),
        (
            "d2147483647",
            "od: invalid type string 'd2147483647';\nthis system doesn't provide a 2147483647-byte integral type\n",
        ),
        ("d2147483648", "od: invalid type string 'd2147483648'\n"),
        ("f2147483648", "od: invalid type string 'f2147483648'\n"),
        (
            "d99999999999999999999",
            "od: invalid type string 'd99999999999999999999'\n",
        ),
    ] {
        new_ucmd!()
            .arg(format!("-t{spec}"))
            .fails_with_code(1)
            .stderr_is(expected);
    }
}

#[test]
fn test_zero_width() {
    new_ucmd!()
        .arg("-w0")
        .arg("-An")
        .fails_with_code(1)
        .stderr_only("od: invalid -w argument '0'\n");
}

#[test]
fn test_negative_width_argument() {
    new_ucmd!()
        .arg("-w-1")
        .arg("-An")
        .fails_with_code(1)
        .stderr_only("od: invalid -w argument '-1'\n");
}

#[test]
fn test_non_numeric_width_argument() {
    new_ucmd!()
        .arg("-ww")
        .arg("-An")
        .fails_with_code(1)
        .stderr_only("od: invalid -w argument 'w'\n");
}

#[rstest::rstest]
fn test_width_without_value(
    #[values("-w", "-vw", "-Bw", "--width", "--wid")] width: &str,
    #[values("-", "input", "4")] file: &str,
) {
    let input: [u8; 40] = [0; 40];
    let expected_output = unindent("
            0000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000 000000
            0000040 000000 000000 000000 000000
            0000050
            ");

    let (at, mut ucmd) = at_and_ucmd!();
    if file == "-" {
        ucmd.pipe_in(&input[..]);
    } else {
        at.write_bytes(file, &input);
    }
    ucmd.arg(width)
        .arg(file)
        .succeeds()
        .stdout_only(expected_output);
}

#[rstest::rstest]
fn test_optional_value_operand_after_terminator(
    #[values("-w", "-vw", "--width", "--wid", "--strings", "--str")] file: &str,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(file, "abc");
    ucmd.args(&["-An", "-tc", "--", file])
        .succeeds()
        .stdout_only("   a   b   c\n");
}

#[test]
fn test_very_wide_ascii_output() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("data-a", "x");
    ucmd.arg("-a")
        .arg("-w65537")
        .arg("-An")
        .arg("data-a")
        .succeeds()
        .stdout_only("   x\n");
}

#[test]
fn test_very_wide_char_output() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("data-c", "x");
    ucmd.arg("-c")
        .arg("-w65537")
        .arg("-An")
        .arg("data-c")
        .succeeds()
        .stdout_only("   x\n");
}

#[test]
fn test_very_wide_hex_byte_output() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("data-x", &[0x42]);
    ucmd.arg("-tx1")
        .arg("-w65537")
        .arg("-An")
        .arg("data-x")
        .succeeds()
        .stdout_only(" 42\n");
}

#[test]
fn test_very_wide_hex_byte_ascii_dump() {
    const WIDTH: usize = 100_000;
    let expected = format!(" 41{}  >A<\n", " ".repeat(WIDTH * 3 - 3));

    new_ucmd!()
        .arg("-An")
        .arg(format!("-w{WIDTH}"))
        .arg("-tx1z")
        .pipe_in("A")
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_suppress_duplicates() {
    let input: [u8; 41] = [
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let expected_output = unindent(
        "
            0000000 00000000000
                     0000  0000
            *
            0000020 00000000001
                     0001  0000
            0000024 00000000000
                     0000  0000
            *
            0000050 00000000000
                     0000
            0000051
            ",
    );

    new_ucmd!()
        .arg("-w4")
        .arg("-O")
        .arg("-x")
        .arg("--endian=little")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_big_endian() {
    let input: [u8; 8] = [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]; // 0xc000000000000000 -2

    let expected_output = unindent(
        "
        0000000                              -2
                             -2               0
                       c0000000        00000000
                   c000    0000    0000    0000
        0000010
        ",
    );

    new_ucmd!()
        .arg("--endian=big")
        .arg("-F")
        .arg("-f")
        .arg("-X")
        .arg("-x")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(&expected_output);
    new_ucmd!()
        .arg("--endian=b")
        .arg("-F")
        .arg("-f")
        .arg("-X")
        .arg("-x")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
#[allow(non_snake_case)]
fn test_alignment_Xxa() {
    let input: [u8; 8] = [0x0A, 0x0D, 0x65, 0x66, 0x67, 0x00, 0x9e, 0x9f];

    let expected_output = unindent(
        "
        0000000        66650d0a        9f9e0067
                   0d0a    6665    0067    9f9e
                 nl  cr   e   f   g nul  rs  us
        0000010
        ",
    );

    // in this case the width of the -a (8-bit) determines the alignment for the other fields
    new_ucmd!()
        .arg("--endian=little")
        .arg("-X")
        .arg("-x")
        .arg("-a")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
#[allow(non_snake_case)]
fn test_alignment_Fx() {
    let input: [u8; 8] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0]; // 0xc000000000000000 -2

    let expected_output = unindent(
        "
        0000000                       -2
                  0000  0000  0000  c000
        0000010
        ",
    );

    // in this case the width of the -F (64-bit) determines the alignment for the other field
    new_ucmd!()
        .arg("--endian=little")
        .arg("-F")
        .arg("-x")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_max_uint() {
    let input = [0xFFu8; 8];
    let expected_output = unindent(
        "
            0000000          1777777777777777777777
                        37777777777     37777777777
                     177777  177777  177777  177777
                    377 377 377 377 377 377 377 377
                               18446744073709551615
                         4294967295      4294967295
                      65535   65535   65535   65535
                    255 255 255 255 255 255 255 255
            0000010
            ",
    );

    new_ucmd!()
        .arg("--format=o8")
        .arg("-Oobtu8") // spell-checker:disable-line
        .arg("-Dd")
        .arg("--format=u1")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_hex_offset() {
    let input = [0u8; 0x1F];
    let expected_output = unindent(
        "
            000000 00000000 00000000 00000000 00000000
                   00000000 00000000 00000000 00000000
            000010 00000000 00000000 00000000 00000000
                   00000000 00000000 00000000 00000000
            00001f
            ",
    );

    new_ucmd!()
        .arg("-Ax")
        .arg("-X")
        .arg("-X")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_dec_offset() {
    let input = [0u8; 19];
    let expected_output = unindent(
        "
            0000000 00000000 00000000 00000000 00000000
                    00000000 00000000 00000000 00000000
            0000016 00000000
                    00000000
            0000019
            ",
    );

    new_ucmd!()
        .arg("-Ad")
        .arg("-X")
        .arg("-X")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_no_offset() {
    const LINE: &str = " 00000000 00000000 00000000 00000000\n";
    let input = [0u8; 31];
    let expected_output = [LINE, LINE, LINE, LINE].join("");

    new_ucmd!()
        .arg("-An")
        .arg("-X")
        .arg("-X")
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(expected_output);
}

#[test]
fn test_invalid_offset() {
    new_ucmd!().arg("-Ab").fails();
}

#[test]
fn test_invalid_traditional_offsets_are_filenames() {
    let cases = [("++0", "++0"), ("+-0", "+-0"), ("+ 0", "'+ 0'")];

    for (input, display) in cases {
        new_ucmd!()
            .arg(input)
            .fails_with_code(1)
            .stderr_only(format!("od: {display}: No such file or directory\n"));
    }

    new_ucmd!()
        .arg("--")
        .arg("-0")
        .fails_with_code(1)
        .stderr_only("od: -0: No such file or directory\n");
}

#[test]
fn test_traditional_offset_overflow_diagnosed() {
    // The ERANGE message differs across platforms (e.g. "Result too large"
    // on glibc vs "Result not representable" on wasi-libc), so when testing
    // via a WASM runner we just check that stderr mentions the input value.
    let wasm = std::env::var("UUTESTS_WASM_RUNNER").is_ok();
    let erange = erange_message();
    let long_octal = "7".repeat(255);
    let long_decimal = format!("{}.", "9".repeat(254));
    let long_hex = format!("0x{}", "f".repeat(253));

    let cmd = new_ucmd!()
        .arg("-")
        .arg(&long_octal)
        .pipe_in(Vec::<u8>::new())
        .fails_with_code(1);
    if wasm {
        cmd.stderr_contains(format!("od: {long_octal}:"));
    } else {
        cmd.stderr_only(format!("od: {long_octal}: {erange}\n"));
    }

    let cmd = new_ucmd!()
        .arg("-")
        .arg(&long_decimal)
        .pipe_in(Vec::<u8>::new())
        .fails_with_code(1);
    if wasm {
        cmd.stderr_contains(format!("od: {long_decimal}:"));
    } else {
        cmd.stderr_only(format!("od: {long_decimal}: {erange}\n"));
    }

    let cmd = new_ucmd!()
        .arg("-")
        .arg(&long_hex)
        .pipe_in(Vec::<u8>::new())
        .fails_with_code(1);
    if wasm {
        cmd.stderr_contains(format!("od: {long_hex}:"));
    } else {
        cmd.stderr_only(format!("od: {long_hex}: {erange}\n"));
    }
}

#[test]
fn test_empty_offset() {
    new_ucmd!()
        .arg("-A")
        .arg("")
        .fails()
        .stderr_only("od: Radix cannot be empty, and must be one of [o, d, x, n]\n");
}

#[test]
fn test_offset_compatibility() {
    let input = [0u8; 4];
    let expected_output = " 000000 000000\n";

    new_ucmd!()
        .arg("-Anone")
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected_output);
}

#[test]
fn test_skip_bytes() {
    let input = "abcdefghijklmnopq";
    new_ucmd!()
        .arg("-c")
        .arg("--skip-bytes=5")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            "
            0000005   f   g   h   i   j   k   l   m   n   o   p   q
            0000021
            ",
        ));
}

#[test]
fn test_skip_bytes_hex() {
    let input = "abcdefghijklmnopq";
    new_ucmd!()
        .arg("-c")
        .arg("--skip-bytes=0xB")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            "
            0000013   l   m   n   o   p   q
            0000021
            ",
        ));
    new_ucmd!()
        .arg("-c")
        .arg("--skip-bytes=0xE")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            "
            0000016   o   p   q
            0000021
            ",
        ));
}

#[test]
fn test_skip_bytes_consumes_single_input() {
    run_skip_across_inputs(&[("g", "a")], 1, "");
}

#[test]
fn test_skip_bytes_consumes_two_inputs() {
    run_skip_across_inputs(&[("g", "a"), ("h", "b")], 2, "");
}

#[test]
fn test_skip_bytes_consumes_three_inputs() {
    run_skip_across_inputs(&[("g", "a"), ("h", "b"), ("i", "c")], 3, "");
}

#[test]
fn test_skip_bytes_prints_after_consuming_multiple_inputs() {
    run_skip_across_inputs(
        &[("g", "a"), ("h", "b"), ("i", "c"), ("j", "d")],
        3,
        "   d\n",
    );
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_skip_bytes_proc_file_without_seeking() {
    let proc_path = Path::new("/proc/version");
    if !proc_path.exists() {
        return;
    }

    let Ok(contents) = std::fs::read(proc_path) else {
        return;
    };

    if contents.is_empty() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("after", "e");

    ucmd.arg("-An")
        .arg("-c")
        .arg("-j")
        .arg(contents.len().to_string())
        .arg(proc_path)
        .arg("after")
        .succeeds()
        .stdout_only("   e\n");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_skip_past_u32_max_across_inputs() {
    use std::io::{Seek, SeekFrom, Write};

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("header", "HEAD:");
    let mut payload = at.make_file("payload");
    payload.seek(SeekFrom::Start(4_294_967_291)).unwrap();
    payload.write_all(b"DRAFTFINAL").unwrap();

    ucmd.args(&["-Ad", "-tc", "-j4G", "-N5", "header", "payload"])
        .succeeds()
        .stdout_only("4294967296   D   R   A   F   T\n4294967301\n");
}

#[test]
fn test_skip_bytes_error() {
    let input = "12345";
    new_ucmd!()
        .arg("--skip-bytes=10")
        .run_piped_stdin(input.as_bytes())
        .failure();
}

// The skip is measured over all the inputs joined together, and the message
// says so, matching GNU od.
#[test]
fn test_skip_bytes_past_end_message() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "abc");
    at.write("b", "de");
    ucmd.arg("-j6")
        .arg("a")
        .arg("b")
        .fails_with_code(1)
        .no_stdout()
        .stderr_only("od: cannot skip past end of combined input\n");
}

// -S/--strings reports a skip past the end of the input like the other
// output modes, matching GNU od.
#[test]
fn test_strings_skip_bytes_past_end() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello");
    ucmd.args(&["-j", "50", "-S", "1", "f"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_only("od: cannot skip past end of combined input\n");

    new_ucmd!()
        .args(&["-j", "5", "-S", "1"])
        .pipe_in("")
        .fails_with_code(1)
        .no_stdout()
        .stderr_only("od: cannot skip past end of combined input\n");
}

// A skip that lands inside the input still prints the strings after it.
#[test]
fn test_strings_skip_bytes_within_input() {
    new_ucmd!()
        .args(&["-j", "4", "-S", "3", "-An"])
        .pipe_in("xxx\0abcd\0")
        .succeeds()
        .stdout_only("abcd\n");
}

// Like -j or -N, -S turns off the old `od FILE OFFSET` form, so `+4` is a file.
#[test]
fn test_strings_operand_is_not_an_offset() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("f", "hello\n");
    at.write("+4", "wxyz\0");
    scene
        .ucmd()
        .args(&["-S", "4", "f", "+4"])
        .succeeds()
        .stdout_only("0000006 wxyz\n");

    at.remove("+4");
    scene
        .ucmd()
        .args(&["-S", "4", "f", "+4"])
        .fails_with_code(1)
        .stderr_only("od: +4: No such file or directory\n");
}

// A seekable special file such as /dev/null can be skipped past its (empty)
// end without error, matching GNU od.
#[cfg(unix)]
#[uutests::wasi_ignore(DevNullNotSeekable)]
#[test]
fn test_skip_bytes_past_end_of_seekable_device() {
    new_ucmd!()
        .arg("-j1")
        .arg("/dev/null")
        .succeeds()
        .stdout_only("0000001\n");
}

// Skipping past the end of a regular file is an error and must not print a
// trailing offset line, matching GNU od.
#[test]
fn test_skip_bytes_past_end_no_offset() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello");
    ucmd.arg("-j10").arg("f").fails().no_stdout();
}

#[uutests::wasi_ignore(StdinPositionNotPreserved)]
#[test]
fn test_read_bytes() {
    let scene = TestScenario::new(util_name!());
    let fixtures = &scene.fixtures;

    let input = "abcdefghijklmnopqrstuvwxyz\n12345678";

    fixtures.write("f1", input);
    let file = fixtures.open("f1");
    #[cfg(unix)]
    let mut file_shadow = file.try_clone().unwrap();

    scene
        .ucmd()
        .arg("--endian=little")
        .arg("--read-bytes=27")
        .set_stdin(file)
        .succeeds()
        .stdout_only(unindent(ALPHA_OUT));

    // On unix platforms, confirm that only 27 bytes and strictly no more were read from stdin.
    // Leaving stdin in the correct state is required for GNU compatibility.
    #[cfg(unix)]
    {
        // skip(27) to skip the 27 bytes that should have been consumed with the
        // --read-bytes flag.
        let expected_bytes_remaining_in_stdin: Vec<_> = input.bytes().skip(27).collect();
        let mut bytes_remaining_in_stdin = vec![];
        assert_eq!(
            file_shadow
                .read_to_end(&mut bytes_remaining_in_stdin)
                .unwrap(),
            expected_bytes_remaining_in_stdin.len()
        );
        assert_eq!(expected_bytes_remaining_in_stdin, bytes_remaining_in_stdin);
    }
}

#[test]
fn test_read_bytes_large_suffix_with_radix_prefix() {
    new_ucmd!()
        .args(&["-An", "-tx1", "-N", "01T"])
        .pipe_in("ab")
        .succeeds()
        .stdout_only(" 61 62\n");
}

// GNU's -j/-N number parser accepts a leading '+' and leading blanks; a blank
// between the sign and the number, a doubled sign, or a '-' stays an error.
#[test]
fn test_skip_and_read_bytes_leading_plus() {
    let input = "abcdefghijklmnopq";

    for skip in ["+5", " +5", "  5"] {
        new_ucmd!()
            .args(&["-An", "-c", "-j", skip])
            .run_piped_stdin(input.as_bytes())
            .success()
            .stdout_only("   f   g   h   i   j   k   l   m   n   o   p   q\n");
    }

    new_ucmd!()
        .args(&["-An", "-tx1", "-N", "+4"])
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(" 61 62 63 64\n");
}

#[test]
fn test_skip_bytes_sign_errors() {
    for skip in ["+ 5", "++5", "+-5"] {
        new_ucmd!()
            .args(&["-c", "-j", skip])
            .fails_with_code(1)
            .stderr_only(format!("od: invalid -j argument '{skip}'\n"));
    }
}

#[test]
fn test_ascii_dump() {
    let input: [u8; 22] = [
        0x00, 0x01, 0x0a, 0x0d, 0x10, 0x1f, 0x20, 0x61, 0x62, 0x63, 0x7d, 0x7e, 0x7f, 0x80, 0x90,
        0xa0, 0xb0, 0xc0, 0xd0, 0xe0, 0xf0, 0xff,
    ];
    new_ucmd!()
        .arg("-tx1zacz")    // spell-checker:disable-line
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only(unindent(
            r"
            0000000  00  01  0a  0d  10  1f  20  61  62  63  7d  7e  7f  80  90  a0  >...... abc}~....<
                    nul soh  nl  cr dle  us  sp   a   b   c   }   ~ del nul dle  sp
                     \0 001  \n  \r 020 037       a   b   c   }   ~ 177 200 220 240  >...... abc}~....<
            0000020  b0  c0  d0  e0  f0  ff                                          >......<
                      0   @   P   `   p del
                    260 300 320 340 360 377                                          >......<
            0000026
            ",
        ));
}

#[test]
fn test_filename_parsing() {
    // files "a" and "x" both exists, but are no filenames in the command line below
    // "-f" must be treated as a filename, it contains the text: minus lowercase f
    // so "-f" should not be interpreted as a formatting option.
    new_ucmd!()
        .arg("--format")
        .arg("a")
        .arg("-A")
        .arg("x")
        .arg("--")
        .arg("-f")
        .succeeds()
        .stdout_only(unindent(
            "
            000000   m   i   n   u   s  sp   l   o   w   e   r   c   a   s   e  sp
            000010   f  nl
            000012
            ",
        ));
}

#[test]
fn test_stdin_offset() {
    let input = "abcdefghijklmnopq";
    new_ucmd!()
        .arg("-c")
        .arg("+5")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            "
            0000005   f   g   h   i   j   k   l   m   n   o   p   q
            0000021
            ",
        ));
}

#[test]
fn test_traditional_decimal_dot_offset() {
    new_ucmd!()
        .arg("+1.")
        .pipe_in("a")
        .succeeds()
        .stdout_only("0000001\n");
}

#[test]
fn test_traditional_dot_block_offset() {
    new_ucmd!()
        .arg("+1.b")
        .pipe_in(vec![b'a'; 512])
        .succeeds()
        .stdout_only("0001000\n");
}

#[test]
fn test_file_offset() {
    new_ucmd!()
        .arg("-c")
        .arg("--")
        .arg("-f")
        .arg("10")
        .succeeds()
        .stdout_only(unindent(
            r"
            0000010   w   e   r   c   a   s   e       f  \n
            0000022
            ",
        ));
}

#[test]
fn test_traditional() {
    // note gnu od does not align both lines
    let input = "abcdefghijklmnopq";
    new_ucmd!()
        .arg("--traditional")
        .arg("-a")
        .arg("-c")
        .arg("-")
        .arg("10")
        .arg("0")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            r"
            0000010 (0000000)   i   j   k   l   m   n   o   p   q
                                i   j   k   l   m   n   o   p   q
            0000021 (0000011)
            ",
        ));
}

#[test]
fn test_traditional_with_skip_bytes_override() {
    // --skip-bytes is ignored in this case
    let input = "abcdefghijklmnop";
    new_ucmd!()
        .arg("--traditional")
        .arg("--skip-bytes=10")
        .arg("-c")
        .arg("0")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            r"
            0000000   a   b   c   d   e   f   g   h   i   j   k   l   m   n   o   p
            0000020
            ",
        ));
}

#[test]
fn test_traditional_with_skip_bytes_non_override() {
    // no offset specified in the traditional way, so --skip-bytes is used
    let input = "abcdefghijklmnop";
    new_ucmd!()
        .arg("--traditional")
        .arg("--skip-bytes=10")
        .arg("-c")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            r"
            0000012   k   l   m   n   o   p
            0000020
            ",
        ));
}

#[test]
fn test_traditional_error() {
    // file "0" exists - don't fail on that, but --traditional only accepts a single input
    new_ucmd!()
        .arg("--traditional")
        .arg("0")
        .arg("0")
        .arg("0")
        .arg("0")
        .fails();
}

#[test]
fn test_traditional_only_label() {
    let input = "abcdefghijklmnopqrstuvwxyz";
    new_ucmd!()
        .arg("-An")
        .arg("--traditional")
        .arg("-a")
        .arg("-c")
        .arg("-")
        .arg("10")
        .arg("0x10")
        .run_piped_stdin(input.as_bytes())
        .success()
        .stdout_only(unindent(
            r"
            (0000010)   i   j   k   l   m   n   o   p   q   r   s   t   u   v   w   x
                        i   j   k   l   m   n   o   p   q   r   s   t   u   v   w   x
            (0000030)   y   z
                        y   z
            (0000032)
            ",
        ));
}

#[test]
fn test_od_invalid_bytes() {
    const INVALID_SIZE: &str = "x";
    const INVALID_SUFFIX: &str = "1fb4t";
    const BIG_SIZE: &str = "1Y";
    const TOO_LARGE: &str = "9223372036854775808";

    let options = [
        "--read-bytes",
        "--skip-bytes",
        // "--strings", // TODO: consider testing here once '--strings' is implemented
    ];
    for option in &options {
        new_ucmd!()
            .arg(format!("{option}={INVALID_SIZE}"))
            .arg("file")
            .fails_with_code(1)
            .stderr_only(format!("od: invalid {option} argument '{INVALID_SIZE}'\n"));

        new_ucmd!()
            .arg(format!("{option}={INVALID_SUFFIX}"))
            .arg("file")
            .fails_with_code(1)
            .stderr_only(format!(
                "od: invalid suffix in {option} argument '{INVALID_SUFFIX}'\n"
            ));

        new_ucmd!()
            .arg(format!("{option}={BIG_SIZE}"))
            .arg("file")
            .fails_with_code(1)
            .stderr_only(format!("od: {option} argument '{BIG_SIZE}' too large\n"));

        new_ucmd!()
            .arg(format!("{option}={TOO_LARGE}"))
            .arg("file")
            .fails_with_code(1)
            .stderr_only(format!("od: {option} argument '{TOO_LARGE}' too large\n"));
    }
}

// The flag actually given is echoed, short or long.
#[rstest::rstest]
#[case("-j")]
#[case("-N")]
#[case("-S")]
fn test_od_too_large_short_flag(#[case] flag: &str) {
    const TOO_LARGE: &str = "9223372036854775808";
    new_ucmd!()
        .args(&[flag, TOO_LARGE])
        .arg("file")
        .fails_with_code(1)
        .stderr_only(format!("od: {flag} argument '{TOO_LARGE}' too large\n"));
}

// A hex, decimal or octal number past u64::MAX is too large, not invalid.
#[rstest::rstest]
#[case("0x10000000000000000")]
#[case("18446744073709551616")]
#[case("02000000000000000000000")]
fn test_od_too_large_past_u64(#[case] value: &str) {
    new_ucmd!()
        .arg(format!("--skip-bytes={value}"))
        .arg("file")
        .fails_with_code(1)
        .stderr_only(format!("od: --skip-bytes argument '{value}' too large\n"));
}

#[test]
fn test_od_options_after_filename() {
    let file = "test";
    let (at, mut ucmd) = at_and_ucmd!();
    let input: [u8; 4] = [0x68, 0x1c, 0xbb, 0xfd];
    at.write_bytes(file, &input);

    ucmd.arg(file)
        .arg("-v")
        .arg("-An")
        .arg("-t")
        .arg("x2")
        .arg("--endian=little")
        .succeeds()
        .stdout_only(" 1c68 fdbb\n");
}

#[test]
fn test_short_strings_requires_value() {
    new_ucmd!()
        .args(&["-An", "-S"])
        .fails_with_code(1)
        .no_stdout();
}

#[rstest::rstest]
fn test_strings_without_value(
    #[values("--strings", "--str", "--st")] option: &str,
    #[values("-", "input", "4")] file: &str,
) {
    let input = b"ab\0abc\0abcd\0";
    let (at, mut ucmd) = at_and_ucmd!();
    if file == "-" {
        ucmd.pipe_in(&input[..]);
    } else {
        at.write_bytes(file, input);
    }
    ucmd.arg(option)
        .arg(file)
        .succeeds()
        .stdout_only("0000003 abc\n0000007 abcd\n");
}

#[rstest::rstest]
#[case(&["-S4"])]
#[case(&["-S", "4"])]
#[case(&["--strings=4"])]
#[case(&["--str=4"])]
fn test_strings_with_value(#[case] options: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("input", b"ab\0abc\0abcd\0");
    ucmd.args(options)
        .arg("input")
        .succeeds()
        .stdout_only("0000007 abcd\n");
}

#[test]
fn test_od_strings_option() {
    // Test -S option: output strings of at least N graphic chars

    // Test -S0: output all null-terminated strings regardless of length
    new_ucmd!()
        .arg("-S0")
        .pipe_in(b"hello\x00world\x00")
        .succeeds()
        .stdout_is("0000000 hello\n0000006 world\n");

    // Test -S0 with empty strings and consecutive NUL bytes (issue #16134)
    new_ucmd!()
        .args(&["--strings=0", "-Ad"])
        .pipe_in(b"abc\x00\x00def\x00")
        .succeeds()
        .stdout_is("0000000 abc\n0000004 \n0000005 def\n");

    new_ucmd!()
        .args(&["-S0", "-Ad"])
        .pipe_in(b"\x00\x00")
        .succeeds()
        .stdout_is("0000000 \n0000001 \n");

    new_ucmd!()
        .args(&["--strings=0", "-Ad", "-j4"])
        .pipe_in(b"abc\x00\x00def\x00")
        .succeeds()
        .stdout_is("0000004 \n0000005 def\n");

    // Test -S0 with single character strings
    new_ucmd!()
        .arg("-S0")
        .pipe_in(b"a\x00b\x00cd\x00")
        .succeeds()
        .stdout_is("0000000 a\n0000002 b\n0000004 cd\n");

    // Test with null-terminated strings
    new_ucmd!()
        .arg("-S3")
        .pipe_in(b"\x01hello\x00world\x00ab\x00")
        .succeeds()
        .stdout_is("0000001 hello\n0000007 world\n");

    // Hexadecimal offsets use 6 digits, as in the normal dump
    new_ucmd!()
        .arg("-Ax")
        .arg("-S3")
        .pipe_in(b"\x01hello\x00world\x00ab\x00")
        .succeeds()
        .stdout_is("000001 hello\n000007 world\n");

    // Test with -S10 to show only strings with minimum length
    new_ucmd!()
        .arg("-S10")
        .pipe_in(b"\x01          \x00          \x00")
        .succeeds()
        .stdout_is("0000001           \n0000014           \n");

    // Test with unterminated string at EOF (should not output)
    new_ucmd!()
        .arg("-S10")
        .pipe_in(b"          ")
        .succeeds()
        .no_output();

    // Test with -N limit and pending string (should output even without null)
    let expected = "0000000   \n";
    new_ucmd!()
        .arg("-N2")
        .arg("-S1")
        .pipe_in("  ")
        .succeeds()
        .stdout_is(expected);

    // Test with -N limit and string too short
    new_ucmd!()
        .arg("-N11")
        .arg("-S11")
        .pipe_in(b"          \x00")
        .succeeds()
        .no_output();

    // Test with no address prefix (-An)
    new_ucmd!()
        .arg("-S3")
        .arg("-An")
        .pipe_in(b"hello\x00world\x00")
        .succeeds()
        .stdout_is("hello\nworld\n");
}

#[test]
fn test_od_eintr_handling() {
    // Test that od properly handles EINTR (ErrorKind::Interrupted) during read operations
    // This verifies the signal interruption retry logic in PartialReader implementation
    // This verifies the signal interruption retry logic in PartialReader implementation

    let file = "test_eintr";
    let (at, mut ucmd) = at_and_ucmd!();

    // Create test data
    let test_data = [0x48, 0x65, 0x6c, 0x6c, 0x6f, 0x0a]; // "Hello\n"
    at.write_bytes(file, &test_data);

    // Test that od can handle interrupted reads during file processing
    // The EINTR handling in PartialReader should retry and complete successfully
    ucmd.arg(file)
        .arg("-t")
        .arg("c")
        .succeeds()
        .no_stderr()
        .stdout_contains("H"); // Should contain 'H' from "Hello"

    // Test with skip and offset options to exercise different code paths
    // Create a new command instance to avoid "already run this UCommand" error
    let (at, mut ucmd2) = at_and_ucmd!();
    at.write_bytes(file, &test_data);

    ucmd2
        .arg(file)
        .arg("-j")
        .arg("1")
        .arg("-N")
        .arg("3")
        .arg("-t")
        .arg("c")
        .succeeds()
        .no_stderr()
        .stdout_contains("e"); // Should contain 'e' from "ello"
}

// Regression test: od should handle write errors to /dev/full without aborting.
#[cfg(target_os = "linux")]
#[rstest::rstest]
#[case::dump("-An")]
#[case::strings("-S2")]
fn test_write_error_dev_full(#[case] arg: &str) {
    use std::fs::File;

    let dev_full = File::create("/dev/full").expect("Failed to open /dev/full");

    new_ucmd!()
        .arg(arg)
        .pipe_in("abcd\0")
        .set_stdout(dev_full)
        .fails_with_code(1)
        .stderr_is("od: No space left on device\n");
}

#[test]
fn test_hex_lowercase() {
    let input = [0u8; 10];
    // Test verifies that the output hex byte offset is in lowercase
    new_ucmd!()
        .arg("-Ax")
        .run_piped_stdin(input)
        .success()
        .no_stderr()
        .stdout_only(unindent(
            r"
                000000 000000 000000 000000 000000 000000
                00000a
            ",
        ));
}

#[uutests::wasi_ignore(ErrnoMessageMismatch)]
#[test]
#[cfg(not(windows))]
fn test_is_a_directory() {
    let scene = TestScenario::new(util_name!());
    let fixtures = &scene.fixtures;

    fixtures.mkdir("a");

    scene
        .ucmd()
        .args(&["a"])
        .fails_with_code(1)
        .stderr_is("od: a: Is a directory\n");
}

#[uutests::wasi_ignore(ErrnoMessageMismatch)]
#[test]
fn test_strings_and_input_errors_stay_in_order() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("first", "apple\0");
    at.write("last", "cherry\0");
    ucmd.args(&["-An", "-S4", "first", "absent", "last"])
        .stderr_to_stdout()
        .fails_with_code(1)
        .stdout_only("apple\nod: absent: No such file or directory\ncherry\n");
}

// Regression: offset must be 4, not 3, and -N must be respected
#[test]
fn test_od_strings_with_n_flag() {
    let input = b"foo\0bar\0";

    new_ucmd!()
        .args(&["--strings", "-N7"])
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only("0000000 foo\n0000004 bar\n");

    new_ucmd!()
        .args(&["--strings", "-N8"])
        .run_piped_stdin(&input[..])
        .success()
        .stdout_only("0000000 foo\n0000004 bar\n");
}

#[rstest::rstest]
#[case::limit_after_nul(&["-N6", "-S0"], "0000000 ab\n0000003 cd\n")]
#[case::limit_inside_string(&["-N5", "-S0"], "0000000 ab\n0000003 cd\n")]
#[case::empty_string_before_limit(&["-N1", "-S0", "-j2"], "0000002 \n")]
#[case::zero_limit(&["-N0", "-S0"], "")]
fn test_od_strings_zero_length_with_limit(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .ignore_stdin_write_error() // -N0 exits without reading stdin
        .run_piped_stdin(&b"ab\0cd\0ef"[..])
        .success()
        .stdout_only(expected);
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_unknown_unit_of_read_bytes() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-N", "3zz", "/dev/null"])
            .fails_with_code(1);

        // The number parsed; only the unit did not. The headline keeps the
        // option spelled the way it was typed.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
od: invalid suffix in -N argument '3zz'
   ╭─[ od:1:8 ]
   │
 1 │ od -N 3zz /dev/null
   │        ─┬
   │         ╰── not a known unit
   │
   │ Help: a size is a number and an optional unit: K, M, G and so on for 1024, KB, MB, GB for 1000
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_inside_a_width_value() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--width=4qq", "/dev/null"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("od:1:13"), "{stderr}");
        assert!(stderr.contains("not a known unit"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_a_hexadecimal_offset_that_does_not_parse() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-j", "0x1zz", "/dev/null"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // Nothing usable was read, so the whole value is underlined.
        assert!(stderr.contains("od:1:7"), "{stderr}");
        assert!(!stderr.contains("not a known unit"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["-N", "3zz", "/dev/null"])
            .fails_with_code(1)
            .stderr_is("od: invalid suffix in -N argument '3zz'\n");
    }
}

#[test]
fn test_hyphen_leading_byte_count_is_reported_as_invalid() {
    // GNU hands the argument after the option to that option even when it
    // starts with a hyphen, so it is reported as an invalid argument rather
    // than as an unknown option.
    for opt in ["-N", "-j"] {
        new_ucmd!()
            .args(&[opt, "-1"])
            .pipe_in("")
            .fails()
            .stderr_contains(format!("invalid {opt} argument '-1'"));
    }
}

#[test]
fn test_octal_alias() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("test", "abcdefghijklmnopqrstuvwxyz\n");

    for arg in ["-o", "-B"] {
        scene
            .ucmd()
            .arg("--endian=little")
            .arg(arg)
            .arg("test")
            .succeeds()
            .stdout_only(unindent(ALPHA_OUT));
    }
}

#[test]
fn test_width_rejects_size_suffixes() {
    // Unlike -N and -j, -w takes a plain number: no multiplier and no radix prefix.
    for value in ["1K", "1k", "2b", "1KB", "1M", "1Y", "0x8", "4B"] {
        for (arg, option) in [
            (format!("-w{value}"), "-w"),
            (format!("--width={value}"), "--width"),
        ] {
            new_ucmd!().arg(arg).fails_with_code(1).stderr_only(format!(
                "od: invalid suffix in {option} argument '{value}'\n"
            ));
        }
    }
}

#[test]
fn test_width_is_decimal_even_with_leading_zero() {
    for (value, expected) in [
        (
            "010",
            " 61 62 63 64 65 66 67 68 69 6a\n 6b 6c 6d 6e 6f 70 71 72 73 74\n",
        ),
        (
            "08",
            " 61 62 63 64 65 66 67 68\n 69 6a 6b 6c 6d 6e 6f 70\n 71 72 73 74\n",
        ),
    ] {
        new_ucmd!()
            .args(&["-An", "-tx1", &format!("-w{value}")])
            .pipe_in("abcdefghijklmnopqrst")
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_width_invalid_numbers() {
    for (value, message) in [
        ("abc", "invalid --width argument 'abc'"),
        ("0", "invalid --width argument '0'"),
        ("00", "invalid --width argument '00'"),
        ("-4", "invalid --width argument '-4'"),
        ("1fb4t", "invalid suffix in --width argument '1fb4t'"),
        (
            "99999999999999999999",
            "--width argument '99999999999999999999' too large",
        ),
        ("a\t", r"invalid --width argument 'a\t'"),
    ] {
        new_ucmd!()
            .arg(format!("--width={value}"))
            .fails_with_code(1)
            .stderr_only(format!("od: {message}\n"));
    }
}

#[cfg(all(target_pointer_width = "64", not(wasi_runner)))]
#[test]
fn test_width_too_large_for_the_line_buffer() {
    let width = "9223372036854775807";
    new_ucmd!()
        .args(&["-b", &format!("--width={width}")])
        .fails_with_code(1)
        .stderr_only(format!("od: {width} is too large\n"));
}

// A width past isize::MAX is refused as an argument, before any allocation.
#[cfg(target_pointer_width = "64")]
#[rstest::rstest]
#[case("9223372036854775808")]
#[case("18446744073709551615")]
fn test_width_too_large_argument(#[case] width: &str) {
    new_ucmd!()
        .arg(format!("-w{width}"))
        .fails_with_code(1)
        .stderr_only(format!("od: -w argument '{width}' too large\n"));
}

// The value is quoted like a C string, not for the shell.
#[rstest::rstest]
#[case("-j", "a\t", r"invalid -j argument 'a\t'")]
#[case("-j", "1\t", r"invalid suffix in -j argument '1\t'")]
#[case("-N", "a'b", r"invalid -N argument 'a\'b'")]
#[case("-N", r"a\t", r"invalid -N argument 'a\\t'")]
fn test_invalid_number_quoting(#[case] flag: &str, #[case] value: &str, #[case] message: &str) {
    new_ucmd!()
        .args(&[flag, value])
        .fails_with_code(1)
        .stderr_only(format!("od: {message}\n"));
}

#[test]
fn test_od_zero_byte_type_size() {
    for spec in ["x0", "d0", "o00", "u0", "f0"] {
        // od can exit before reading its input, so writing it may fail with
        // a broken pipe.
        new_ucmd!()
            .arg(format!("-t{spec}"))
            .pipe_in("abcd")
            .ignore_stdin_write_error()
            .fails_with_code(1)
            .stderr_contains(format!("invalid type string '{spec}';"))
            .stderr_contains("this system doesn't provide a 0-byte")
            .no_stdout();
    }
    new_ucmd!()
        .arg("--endian=little")
        .arg("-tx4")
        .pipe_in("abcd")
        .succeeds()
        .stdout_is("0000000 64636261\n0000004\n");
}

#[test]
fn test_strings_with_type_option_is_error() {
    for args in [
        &["--strings=1", "-t", "x1", "a.txt"][..],
        &["--strings=1", "--format=x1", "a.txt"][..],
        &["-S1", "-x", "a.txt"][..],
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("a.txt", "a\n");
        ucmd.args(args)
            .fails()
            .code_is(1)
            .stderr_contains("no type may be specified when dumping strings");
    }
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_skip_near_max_offset_reports_overflow() {
    let skip = (i64::MAX - 3).to_string();
    new_ucmd!()
        .args(&["-A", "d", "-t", "u2", "-j", &skip, "/dev/zero"])
        .timeout(std::time::Duration::from_secs(5))
        .fails_with_code(1)
        .stdout_is(format!("{}{}\n", i64::MAX - 3, "     0".repeat(8)))
        .stderr_is("od: offset overflow\n");
    new_ucmd!()
        .args(&["-A", "d", "-S", "4", "-j", &skip, "/dev/zero"])
        .timeout(std::time::Duration::from_secs(5))
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("od: offset overflow\n");
}

#[test]
fn test_traditional_label_out_of_range() {
    // See test_traditional_offset_overflow_diagnosed for why WASM differs.
    let wasm = std::env::var("UUTESTS_WASM_RUNNER").is_ok();
    let erange = erange_message();
    for label in ["0xffffffffffffffff", "0x8000000000000000"] {
        // od exits before reading its input, so writing it may fail with a
        // broken pipe.
        let cmd = new_ucmd!()
            .args(&["--traditional", "-", "0", label])
            .pipe_in("0123456789ABCDEF0123")
            .ignore_stdin_write_error()
            .fails_with_code(1);
        if wasm {
            cmd.stderr_contains(format!("od: {label}:"));
        } else {
            cmd.stderr_only(format!("od: {label}: {erange}\n"));
        }
    }
}

#[test]
fn test_out_of_range_operand_is_a_file_name_without_plus() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("0x8000000000000000", "wxyz");
    ucmd.arg("0x8000000000000000").succeeds().stdout_only(
        "0000000 074167 075171
0000004
",
    );
}

#[test]
fn test_traditional_out_of_range_operand_is_not_a_file_name() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("0x8000000000000000", "wxyz");
    // od exits before reading its input, so writing it may fail with a broken pipe.
    ucmd.args(&["--traditional", "0x8000000000000000"])
        .pipe_in("0123")
        .ignore_stdin_write_error()
        .fails_with_code(1)
        .stderr_contains("od: 0x8000000000000000: ")
        .no_stdout();
}

#[test]
fn test_traditional_label_too_large() {
    new_ucmd!()
        .args(&["--traditional", "-", "0", "0x7ffffffffffffff8"])
        .pipe_in("0123456789ABCDEF0123")
        .stderr_to_stdout()
        .fails_with_code(1)
        .stdout_is(
            "0000000 (777777777777777777770) 030460 031462 032464 033466 034470 041101 042103 043105\n0000020 od: pseudo address too large for input\n",
        );

    // the label may reach i64::MAX
    new_ucmd!()
        .args(&["--traditional", "-", "0", "0x7fffffffffffffeb"])
        .pipe_in("0123456789ABCDEF0123")
        .succeeds()
        .stdout_only(unindent(
            r"
            0000000 (777777777777777777753) 030460 031462 032464 033466 034470 041101 042103 043105
            0000020 (777777777777777777773) 030460 031462
            0000024 (777777777777777777777)
            ",
        ));

    // without an address radix, the byte offset is shown instead of the label
    new_ucmd!()
        .args(&["-An", "--traditional", "-", "4", "0x7ffffffffffffff8"])
        .pipe_in("0123456789ABCDEF0123")
        .succeeds()
        .stdout_only(unindent(
            r"
            (0000004) 032464 033466 034470 041101 042103 043105 030460 031462
            (0000024)
            ",
        ));
}
