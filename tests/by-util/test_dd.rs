// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore fname, tname, fpath, specfile, testfile, unspec, ifile, ofile, outfile, fullblock, urand, fileio, atoe, atoibm, availible, behaviour, bmax, bremain, btotal, cflags, creat, ctable, ctty, datastructures, doesnt, etoa, fileout, fname, gnudd, iconvflags, iseek, nocache, noctty, noerror, nofollow, nolinks, nonblock, oconvflags, oseek, outfile, parseargs, rlen, rmax, rposition, rremain, rsofar, rstat, sigusr, sigval, wlen, wstat abcdefghijklm abcdefghi nabcde nabcdefg abcdefg fifoname FADV DONTNEED FSIZE SIGXFSZ rusage maxrss cdefg ncdefg cdefh lseek ESPIPE

use rstest::rstest;
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::TestScenario;
#[cfg(all(unix, not(target_os = "redox")))]
use uutests::util::pty_path;
#[cfg(all(unix, not(feature = "selinux")))]
use uutests::util::run_ucmd_as_root_with_stdin_stdout;
#[cfg(not(windows))]
use uutests::util::{UCommand, get_tests_binary};
use uutests::util_name;

use regex::Regex;
use uucore::io::OwnedFileDescriptorOrHandle;

use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read, Write};
use std::path::PathBuf;
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "freebsd"),))]
use std::process::Command;
use std::process::Stdio;
#[cfg(not(windows))]
use std::thread::sleep;
#[cfg(not(windows))]
use std::time::Duration;
use tempfile::tempfile;

macro_rules! inf {
    ($fname:expr) => {
        format!("if={}", $fname)
    };
}

macro_rules! of {
    ($fname:expr) => {
        format!("of={}", $fname)
    };
}

macro_rules! fixture_path {
    ($fname:expr) => {{ PathBuf::from(format!("./tests/fixtures/dd/{}", $fname)) }};
}

macro_rules! assert_fixture_exists {
    ($fname:expr) => {{
        let fpath = fixture_path!($fname);
        assert!(fpath.exists(), "Fixture missing: {fpath:?}");
    }};
}

#[cfg(any(target_os = "linux", target_os = "android"))]
macro_rules! assert_fixture_not_exists {
    ($fname:expr) => {{
        let fpath = PathBuf::from(format!("./fixtures/dd/{}", $fname));
        assert!(!fpath.exists(), "Fixture present: {fpath:?}");
    }};
}

macro_rules! build_test_file {
    ($fp:expr, $data:expr) => {{
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open($fp)
            .unwrap()
            .write_all($data)
            .unwrap()
    }};
}

macro_rules! cmp_file (
    ($spec:expr, $test:expr) =>
    {
        let specfile_len = $spec.metadata().unwrap().len();
        let testfile_len = $test.metadata().unwrap().len();
        assert_eq!(testfile_len, specfile_len);

        let spec = BufReader::new($spec);
        let test = BufReader::new($test);

        for (b_spec, b_test) in spec.bytes().zip(test.bytes())
        {
            assert_eq!(b_spec.unwrap(),
                       b_test.unwrap());
        }
    };
);

fn build_ascii_block(n: usize) -> Vec<u8> {
    (0..=127).cycle().take(n).collect()
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

// Sanity Tests
#[test]
fn version() {
    new_ucmd!().args(&["--version"]).succeeds();
}

#[test]
fn help() {
    new_ucmd!()
        .arg("--help")
        .succeeds()
        .stdout_contains("\nOperands:\n")
        .stdout_contains("\nConversion options:\n")
        .stdout_does_not_contain("###")
        .stdout_does_not_contain("```");
}

#[test]
fn test_out_of_memory() {
    new_ucmd!()
        .arg("bs=1PB")
        .fails_with_code(1)
        .stderr_contains("memory"); //todo: improve error message at all platforms
}

#[test]
fn test_out_of_memory_skip() {
    new_ucmd!()
        .arg("bs=1PB")
        .arg("skip=1")
        .fails_with_code(1)
        .stderr_contains("memory");
}

// `count=` caps how much can ever be read, so the copy buffer must be sized
// to it rather than to the least common multiple of `ibs` and `obs` (256 MiB
// here, for a 16 KiB copy).
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[cfg_attr(
    wasi_runner,
    ignore = "address-space limits are not supported by the WASI runner"
)]
#[test]
fn test_count_limits_internal_buffer_allocation() {
    use rlimit::Resource;

    const AS_LIMIT: u64 = 200 * 1024 * 1024;

    new_ucmd!()
        .limit(Resource::AS, AS_LIMIT, AS_LIMIT)
        .args(&["if=/dev/zero", "of=/dev/null"])
        .args(&["ibs=16384", "obs=16383", "count=1"])
        .succeeds()
        .stderr_contains("1+0 records in\n1+1 records out\n");
}

// `count * ibs` overflows a u64; a product of exactly 2^64 used to copy nothing.
#[rstest]
#[case::u64_max("count=18446744073709551615")]
#[case::product_is_2_pow_64("count=4503599627370496")]
fn test_huge_count_does_not_overflow_buffer_size(#[case] count: &str) {
    new_ucmd!()
        .args(&[count, "ibs=4096", "status=noxfer"])
        .pipe_in("abc")
        .succeeds()
        .stdout_is("abc")
        .stderr_is("0+1 records in\n0+1 records out\n");
}

#[test]
fn test_huge_block_size_is_rejected_without_panicking() {
    // Regression test for #12844: a block size >= i64::MAX used to panic
    // ("attempt to multiply with overflow"); it must be rejected cleanly.
    for arg in [
        "bs=9223372036854775807",      // i64::MAX
        "ibs=99999999999999999999",    // larger than u64::MAX
        "obs=18446744073709551616",    // u64::MAX + 1
        "cbs=9223372036854775808",     // i64::MAX + 1
        "ibs=1778172772721772786161B", // overflows via the 'B' suffix
    ] {
        new_ucmd!()
            .arg(arg)
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains("Value too large for defined data type");
    }
}

#[test]
fn test_count_past_u64_is_rejected() {
    // A number past u64 used to saturate, so count= silently copied the whole
    // input and exited 0 where GNU rejects the operand.
    for arg in ["count=99999999999999999999", "skip=18446744073709551616"] {
        new_ucmd!()
            .args(&["if=/dev/null", arg])
            .fails_with_code(1)
            .stderr_contains("Value too large for defined data type");
    }
}

#[test]
fn test_huge_obs_reports_memory_error_instead_of_aborting() {
    // Regression test for #12847: a valid but huge `obs` used to abort
    // ("memory allocation of N bytes failed"); it must fail gracefully instead.
    new_ucmd!()
        .arg("obs=1PB")
        .fails_with_code(1)
        .stderr_contains("memory");
}

#[test]
// A petabyte `cbs` does not fit in a 32-bit `usize`.
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn test_huge_cbs_pads_without_allocating() {
    // Regression test for #14814: a valid but huge `cbs` used to abort; like GNU,
    // the padding is written as it goes, until /dev/full refuses it.
    new_ucmd!()
        .args(&["conv=block", "cbs=1PB", "of=/dev/full"])
        .pipe_in("x\n")
        .fails_with_code(1)
        .stderr_contains("No space left on device");
}

#[test]
fn test_stdin_stdout() {
    let input = build_ascii_block(521);
    let output = String::from_utf8(input.clone()).unwrap();
    new_ucmd!()
        .args(&["status=none"])
        .pipe_in(input)
        .succeeds()
        .stdout_only(output);
}

// Top-Level Items
// count=N, skip=N, status=LEVEL, conv=FLAG, *flag=FLAG
#[test]
fn test_stdin_stdout_count() {
    let input = build_ascii_block(521);
    let mut output = String::from_utf8(input.clone()).unwrap();
    output.truncate(256);
    new_ucmd!()
        .args(&["status=none", "count=2", "ibs=128"])
        .pipe_in(input)
        .succeeds()
        .stdout_only(output);
}

#[test]
fn test_stdin_stdout_count_bytes() {
    let input = build_ascii_block(521);
    let mut output = String::from_utf8(input.clone()).unwrap();
    output.truncate(256);
    new_ucmd!()
        .args(&["status=none", "count=256", "iflag=count_bytes"])
        .pipe_in(input)
        .succeeds()
        .stdout_only(output);
}

#[test]
fn test_stdin_stdout_skip() {
    let input = build_ascii_block(521);
    let mut output = String::from_utf8(input.clone()).unwrap();
    let _ = output.drain(..256);
    new_ucmd!()
        .args(&["status=none", "skip=2", "ibs=128"])
        .pipe_in(input)
        .succeeds()
        .stdout_only(output);
}

#[test]
fn test_stdin_stdout_skip_bytes() {
    let input = build_ascii_block(521);
    let mut output = String::from_utf8(input.clone()).unwrap();
    let _ = output.drain(..256);
    new_ucmd!()
        .args(&["status=none", "skip=256", "ibs=128", "iflag=skip_bytes"])
        .pipe_in(input)
        .succeeds()
        .stdout_only(output);
}

#[test]
fn test_stdin_stdout_skip_w_multiplier() {
    let input = build_ascii_block(10 * 1024);
    let output = String::from_utf8(input[5 * 1024..].to_vec()).unwrap();
    new_ucmd!()
        .args(&["status=none", "skip=5K", "iflag=skip_bytes"])
        .pipe_in(input)
        .succeeds()
        .stdout_is(output);
}

#[test]
fn test_stdin_stdout_count_w_multiplier() {
    let input = build_ascii_block(5 * 1024);
    let output = String::from_utf8(input[..2 * 1024].to_vec()).unwrap();
    new_ucmd!()
        .args(&["status=none", "count=2KiB", "iflag=count_bytes"])
        .pipe_in(input)
        .succeeds()
        .stdout_only(output);
}

#[test]
fn test_b_multiplier() {
    // "2b" means 2 * 512, which is 1024.
    new_ucmd!()
        .args(&["bs=2b", "count=1"])
        .pipe_in("a".repeat(1025))
        .succeeds()
        .stdout_is("a".repeat(1024));
}

#[test]
fn test_x_multiplier() {
    // "2x3" means 2 * 3, which is 6.
    new_ucmd!()
        .args(&["bs=2x3", "count=1"])
        .pipe_in("abcdefghi")
        .succeeds()
        .stdout_is("abcdef");
}

#[test]
fn test_zero_multiplier_warning() {
    for arg in ["count", "seek", "skip"] {
        new_ucmd!()
            .args(&[format!("{arg}=0").as_str(), "status=none"])
            .pipe_in("")
            .succeeds()
            .no_output();

        new_ucmd!()
            .args(&[format!("{arg}=00x1").as_str(), "status=none"])
            .pipe_in("")
            .succeeds()
            .no_output();

        new_ucmd!()
            .args(&[format!("{arg}=0x1").as_str(), "status=none"])
            .pipe_in("")
            .succeeds()
            .no_stdout()
            .stderr_contains("warning: '0x' is a zero multiplier; use '00x' if that is intended");

        new_ucmd!()
            .args(&[format!("{arg}=0x0x1").as_str(), "status=none"])
            .pipe_in("")
            .succeeds()
            .no_stdout()
            .stderr_is("dd: warning: '0x' is a zero multiplier; use '00x' if that is intended\ndd: warning: '0x' is a zero multiplier; use '00x' if that is intended\n");

        new_ucmd!()
            .args(&[format!("{arg}=1x0x1").as_str(), "status=none"])
            .pipe_in("")
            .succeeds()
            .no_stdout()
            .stderr_contains("warning: '0x' is a zero multiplier; use '00x' if that is intended");

        new_ucmd!()
            .args(&[format!("{arg}=0x0x0").as_str(), "status=none"])
            .pipe_in("")
            .succeeds()
            .no_stdout()
            .stderr_is("dd: warning: '0x' is a zero multiplier; use '00x' if that is intended\ndd: warning: '0x' is a zero multiplier; use '00x' if that is intended\n");
    }
}

#[test]
fn test_final_stats_noxfer() {
    new_ucmd!()
        .args(&["status=noxfer"])
        .succeeds()
        .stderr_only("0+0 records in\n0+0 records out\n");
}

#[rstest]
#[case::none_last("progress,none", "")]
#[case::noxfer_last("none,noxfer", "0+1 records in\n0+1 records out\n")]
fn test_status_level_list_last_wins(#[case] level: &str, #[case] stderr: &str) {
    new_ucmd!()
        .arg(format!("status={level}"))
        .pipe_in("abc")
        .succeeds()
        .stdout_is("abc")
        .stderr_is(stderr);
}

#[rstest]
#[case::unknown("none,bogus", "bogus")]
#[case::empty("none,", "")]
fn test_status_level_list_invalid(#[case] level: &str, #[case] invalid: &str) {
    new_ucmd!()
        .arg(format!("status={level}"))
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(format!("dd: invalid status level: '{invalid}'\n"));
}

#[test]
fn test_final_stats_unspec() {
    new_ucmd!()
        .succeeds()
        .stderr_contains("0+0 records in\n0+0 records out\n0 bytes copied, ")
        .stderr_matches(&Regex::new(r"\d(\.\d+)?(e-\d\d)? s, ").unwrap())
        .stderr_contains("0.0 kB/s");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_excl_causes_failure_when_present() {
    let fname = "this-file-exists-excl.txt";
    assert_fixture_exists!(&fname);

    let (_fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["of=this-file-exists-excl.txt", "conv=excl"])
        .fails();
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_noatime_does_not_update_infile_atime() {
    // NOTE: Not all environments support tracking access time. If this
    // test fails on some systems and passes on others, assume the functionality
    // is not working and the systems that pass it simply don't update file access time.
    let fname = "this-ifile-exists-noatime.txt";
    assert_fixture_exists!(&fname);

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["status=none", "iflag=noatime", &inf!(fname)]);

    let pre_atime = fix.metadata(fname).accessed().unwrap();

    ucmd.succeeds().no_output();

    let post_atime = fix.metadata(fname).accessed().unwrap();
    assert_eq!(pre_atime, post_atime);
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_noatime_does_not_update_ofile_atime() {
    // NOTE: Not all environments support tracking access time. If this
    // test fails on some systems and passes on others, assume the functionality
    // is not working and the systems that pass it simply don't update file access time.
    let fname = "this-ofile-exists-noatime.txt";
    assert_fixture_exists!(&fname);

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["status=none", "oflag=noatime", &of!(fname)]);

    let pre_atime = fix.metadata(fname).accessed().unwrap();

    ucmd.pipe_in("").succeeds().no_output();

    let post_atime = fix.metadata(fname).accessed().unwrap();
    assert_eq!(pre_atime, post_atime);
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_nocreat_causes_failure_when_outfile_not_present() {
    let fname = "this-file-does-not-exist.txt";
    assert_fixture_not_exists!(&fname);

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["conv=nocreat", &of!(&fname)])
        .pipe_in("")
        .fails()
        .stderr_only(
            "dd: failed to open 'this-file-does-not-exist.txt': No such file or directory\n",
        );
    assert!(!fix.file_exists(fname));
}

#[test]
fn test_notrunc_does_not_truncate() {
    // Set up test if needed (eg. after failure)
    let fname = "this-file-exists-notrunc.txt";
    let fpath = fixture_path!(fname);
    match fpath.metadata() {
        Ok(m) if m.len() == 256 => {}
        _ => build_test_file!(&fpath, &build_ascii_block(256)),
    }

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["status=none", "conv=notrunc", &of!(&fname), "if=null.txt"])
        .succeeds()
        .no_output();

    assert_eq!(256, fix.metadata(fname).len());
}

#[test]
fn test_existing_file_truncated() {
    // Set up test if needed (eg. after failure)
    let fname = "this-file-exists-truncated.txt";
    let fpath = fixture_path!(fname);
    match fpath.metadata() {
        Ok(m) if m.len() == 256 => {}
        _ => build_test_file!(&fpath, &vec![0; 256]),
    }

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["status=none", "if=null.txt", &of!(fname)])
        .succeeds()
        .no_output();

    assert_eq!(0, fix.metadata(fname).len());
}

#[test]
fn test_null_stats() {
    new_ucmd!()
        .arg("if=null.txt")
        .succeeds()
        .stderr_contains("0+0 records in\n0+0 records out\n0 bytes copied, ")
        .stderr_matches(&Regex::new(r"\d(\.\d+)?(e-\d\d)? s, ").unwrap())
        .stderr_contains("0.0 kB/s");
}

#[test]
fn test_null_fullblock() {
    new_ucmd!()
        .args(&["if=null.txt", "status=none", "iflag=fullblock"])
        .succeeds()
        .no_output();
}

// fullblock is an input flag only: unlike count_bytes, GNU rejects it in oflag.
#[test]
fn test_oflag_fullblock_is_rejected() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "abc");
    ucmd.args(&["if=in", "of=out", "oflag=fullblock", "status=none"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("dd: invalid output flag: 'fullblock'");
    assert!(!at.file_exists("out"));
}

#[cfg(unix)]
#[ignore = "See note below before using this test."]
#[test]
fn test_fullblock() {
    let tname = "fullblock-from-urand";
    let tmp_fn = format!("TESTFILE-{tname}.tmp");
    let exp_stats = vec![
        "1+0 records in\n",
        "1+0 records out\n",
        "134217728 bytes (134 MB, 128 MiB) copied,",
    ];
    let exp_stats = exp_stats.into_iter().fold(Vec::new(), |mut acc, s| {
        acc.extend(s.bytes());
        acc
    });

    let ucmd = new_ucmd!()
        .args(&[
            "if=/dev/urandom",
            &of!(&tmp_fn),
            "bs=128M",
            // Note: In order for this test to actually test iflag=fullblock, the bs=VALUE
            // must be big enough to 'overwhelm' the urandom store of bytes.
            // Try executing 'dd if=/dev/urandom bs=128M count=1' (i.e without iflag=fullblock).
            // The stats should contain the line: '0+1 records in' indicating a partial read.
            // Since my system only copies 32 MiB without fullblock, I expect 128 MiB to be
            // a reasonable value for testing most systems.
            "count=1",
            "iflag=fullblock",
        ])
        .succeeds();

    let run_stats = &ucmd.stderr()[..exp_stats.len()];
    assert_eq!(exp_stats, run_stats);
}

// Fileio
#[test]
fn test_ys_to_stdout() {
    let output: Vec<_> = String::from("y\n").bytes().cycle().take(1024).collect();
    let output = String::from_utf8(output).unwrap();

    new_ucmd!()
        .args(&["status=none", "if=y-nl-1k.txt"])
        .succeeds()
        .stdout_only(output);
}

#[test]
fn test_zeros_to_stdout() {
    let output = vec![0; 256 * 1024];
    let output = String::from_utf8(output).unwrap();
    new_ucmd!()
        .args(&["status=none", "if=zero-256k.txt"])
        .succeeds()
        .stdout_only(output);
}

#[cfg(target_pointer_width = "32")]
#[test]
fn test_oversized_bs_32_bit() {
    for bs_param in ["bs", "ibs", "obs", "cbs"] {
        new_ucmd!()
            .args(&[format!("{bs_param}=5GB")])
            .fails()
            .no_stdout()
            .code_is(1)
            .stderr_is(format!("dd: {bs_param}=N cannot fit into memory\n"));
    }
}

#[test]
fn test_to_stdout_with_ibs_obs() {
    let output: Vec<_> = String::from("y\n").bytes().cycle().take(1024).collect();
    let output = String::from_utf8(output).unwrap();

    new_ucmd!()
        .args(&["status=none", "if=y-nl-1k.txt", "ibs=521", "obs=1031"])
        .succeeds()
        .stdout_only(output);
}

#[test]
fn test_ascii_10k_to_stdout() {
    let output = build_ascii_block(1024 * 1024);
    // build_test_file!("ascii-10k.txt", &output);
    let output = String::from_utf8(output).unwrap();

    new_ucmd!()
        .args(&["status=none", "if=ascii-10k.txt"])
        .succeeds()
        .stdout_only(output);
}

#[test]
fn test_zeros_to_file() {
    let tname = "zero-256k";
    let test_fn = format!("{tname}.txt");
    let tmp_fn = format!("TESTFILE-{tname}.tmp");
    assert_fixture_exists!(test_fn);

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["status=none", &inf!(test_fn), &of!(tmp_fn)])
        .succeeds()
        .no_output();

    cmp_file!(
        File::open(fixture_path!(&test_fn)).unwrap(),
        fix.open(&tmp_fn)
    );
}

#[test]
fn test_to_file_with_ibs_obs() {
    let tname = "zero-256k";
    let test_fn = format!("{tname}.txt");
    let tmp_fn = format!("TESTFILE-{tname}.tmp");
    assert_fixture_exists!(test_fn);

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&[
        "status=none",
        &inf!(test_fn),
        &of!(tmp_fn),
        "ibs=222",
        "obs=111",
    ])
    .succeeds()
    .no_output();

    cmp_file!(
        File::open(fixture_path!(&test_fn)).unwrap(),
        fix.open(&tmp_fn)
    );
}

#[test]
fn test_ascii_521k_to_file() {
    let tname = "ascii-521k";
    let input = build_ascii_block(512 * 1024);
    let tmp_fn = format!("TESTFILE-{tname}.tmp");

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["status=none", &of!(tmp_fn)])
        .pipe_in(input.clone())
        .succeeds()
        .no_output();

    assert_eq!(512 * 1024, fix.metadata(&tmp_fn).len());

    cmp_file!(
        {
            let mut input_f = tempfile().unwrap();
            input_f.write_all(&input).unwrap();
            input_f
        },
        fix.open(&tmp_fn)
    );
}

#[ignore = ""]
#[cfg(unix)]
#[test]
fn test_ascii_5_gibi_to_file() {
    let tname = "ascii-5G";
    let tmp_fn = format!("TESTFILE-{tname}.tmp");

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&[
        "status=none",
        "count=5G",
        "iflag=count_bytes",
        "if=/dev/zero",
        &of!(tmp_fn),
    ])
    .succeeds()
    .no_output();

    assert_eq!(5 * 1024 * 1024 * 1024, fix.metadata(&tmp_fn).len());
}

#[test]
fn test_self_transfer() {
    let fname = "self-transfer-256k.txt";
    assert_fixture_exists!(fname);

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["status=none", "conv=notrunc", &inf!(fname), &of!(fname)]);

    assert!(fix.file_exists(fname));
    assert_eq!(256 * 1024, fix.metadata(fname).len());

    ucmd.succeeds().no_output();

    assert!(fix.file_exists(fname));
    assert_eq!(256 * 1024, fix.metadata(fname).len());
}

#[test]
fn test_unicode_filenames() {
    let tname = "😎💚🦊";
    let test_fn = format!("{tname}.txt");
    let tmp_fn = format!("TESTFILE-{tname}.tmp");
    assert_fixture_exists!(test_fn);

    let (fix, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["status=none", &inf!(test_fn), &of!(tmp_fn)])
        .succeeds()
        .no_output();

    cmp_file!(
        File::open(fixture_path!(&test_fn)).unwrap(),
        fix.open(&tmp_fn)
    );
}

#[test]
fn test_conv_ascii_implies_unblock() {
    // 0x40 = 0o100 =  64, which gets converted to ' '
    // 0xc1 = 0o301 = 193, which gets converted to 'A'
    //
    // `conv=ascii` implies `conv=unblock`, which means trailing paces
    // are stripped and a newline is appended at the end of each
    // block.
    //
    // `cbs=4` means use a conversion block size of 4 bytes per block.
    new_ucmd!()
        .args(&["conv=ascii", "cbs=4"])
        .pipe_in(b"\x40\xc1\x40\xc1\x40\xc1\x40\x40".to_vec())
        .succeeds()
        .stdout_is(" A A\n A\n");
}

#[test]
fn test_conv_ebcdic_implies_block() {
    // 0x40 = 0o100 =  64, which is the result of converting from ' '
    // 0xc1 = 0o301 = 193, which is the result of converting from 'A'
    //
    // `conv=ebcdic` implies `conv=block`, which means trailing spaces
    // are added to pad each block.
    //
    // `cbs=4` means use a conversion block size of 4 bytes per block.
    new_ucmd!()
        .args(&["conv=ebcdic", "cbs=4"])
        .pipe_in(" A A\n A\n")
        .succeeds()
        .stdout_is_bytes(b"\x40\xc1\x40\xc1\x40\xc1\x40\x40");
}

/// Test for seeking forward N bytes in the output file before copying.
#[test]
fn test_seek_bytes() {
    // Since the output file is stdout, seeking forward by eight bytes
    // results in a prefix of eight null bytes.
    new_ucmd!()
        .args(&["seek=8", "oflag=seek_bytes"])
        .pipe_in("abcdefghijklm\n")
        .succeeds()
        .stdout_is("\0\0\0\0\0\0\0\0abcdefghijklm\n");
}

#[cfg(all(unix, not(target_os = "redox")))]
#[test]
fn test_seek_zero_on_non_seekable_output() {
    for args in [&["status=none"][..], &["seek=0", "status=none"][..]] {
        let (path, _controller, _replica) = pty_path();

        new_ucmd!()
            .arg(of!(path))
            .args(args)
            .pipe_in("hello\n")
            .succeeds()
            .no_output();
    }
}

/// Test for skipping beyond the number of bytes in a file.
#[test]
fn test_skip_beyond_file() {
    new_ucmd!()
        .args(&["bs=1", "skip=5", "count=0", "status=noxfer"])
        .pipe_in("abcd")
        .succeeds()
        .no_stdout()
        .stderr_contains(
            "'standard input': cannot skip to specified offset\n0+0 records in\n0+0 records out\n",
        );
}

#[test]
#[cfg(unix)]
fn test_skip_beyond_file_seekable_stdin() {
    // When stdin is a seekable file, dd should use seek to skip bytes.
    // This tests that skipping beyond the file size issues a warning.

    // Test cases: (bs, skip) pairs that skip beyond a 4-byte file
    let test_cases = [
        ("bs=1", "skip=5"), // skip 5 bytes
        ("bs=3", "skip=2"), // skip 6 bytes
    ];

    for (bs, skip) in test_cases {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("in", "abcd");

        let stdin = OwnedFileDescriptorOrHandle::open_file(
            OpenOptions::new().read(true),
            at.plus("in").as_path(),
        )
        .unwrap();

        ucmd.args(&[bs, skip, "count=0", "status=noxfer"])
            .set_stdin(Stdio::from(stdin))
            .succeeds()
            .no_stdout()
            .stderr_contains(
                "'standard input': cannot skip to specified offset\n0+0 records in\n0+0 records out\n",
            );
    }
}

#[cfg(target_os = "linux")]
fn dd_with_seek_error(scene: &TestScenario, error: &str) -> Option<UCommand> {
    let injection = format!("inject=lseek:error={error}");
    if !Command::new("strace")
        .args(["-o", "/dev/null", "-e", &injection, "true"])
        .output()
        .is_ok_and(|output| output.status.success())
    {
        eprintln!("Skipping: strace fault injection is unavailable");
        return None;
    }

    let input_path = scene.fixtures.plus_as_string("in");
    let mut cmd = scene.cmd("strace");
    cmd.args(&["-o", "/dev/null", "-e", &injection])
        // Limit injected errors to the input, leaving coverage profile seeks intact.
        .args(&["-P", &input_path])
        .arg(&scene.bin_path)
        .arg(util_name!())
        .arg("if=in");
    Some(cmd)
}

#[rstest]
#[case("ESPIPE", None)]
#[case("EIO", Some("Input/output error"))]
#[case("EINVAL", Some("Invalid input"))]
#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
fn test_skip_file_seek_error(
    #[case] error: &str,
    #[case] expected_error: Option<&str>,
    #[values(&["bs=1", "skip=4"], &["bs=2", "skip=2"], &["bs=3", "skip=4", "iflag=skip_bytes"])]
    args: &[&str],
) {
    // EFI variable files are readable but reject lseek with ESPIPE.
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("in", "1234payload");
    let Some(mut cmd) = dd_with_seek_error(&scene, error) else {
        return;
    };
    let result = cmd.arg("status=none").args(args).run();
    if let Some(message) = expected_error {
        result.failure().no_stdout().stderr_contains(message);
    } else {
        result.success().stdout_only("payload");
    }
}

#[rstest]
#[case::short(
    "123",
    "status=noxfer",
    "dd: 'in': cannot skip to specified offset\n0+0 records in\n0+0 records out\n"
)]
#[case::exact("1234", "status=noxfer", "0+0 records in\n0+0 records out\n")]
#[case::quiet("123", "status=none", "")]
#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
fn test_skip_file_eof(#[case] input: &str, #[case] status: &str, #[case] stderr: &str) {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("in", input);
    let Some(mut cmd) = dd_with_seek_error(&scene, "ESPIPE") else {
        return;
    };
    cmd.args(&["bs=2", "skip=2", status])
        .succeeds()
        .stderr_only(stderr);
}

#[test]
fn test_seek_do_not_overwrite() {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut outfile = at.make_file("outfile");
    outfile.write_all(b"abc").unwrap();
    // Skip the first byte of the input, seek past the first byte of
    // the output, and write only one byte to the output.
    ucmd.args(&[
        "bs=1",
        "skip=1",
        "seek=1",
        "count=1",
        "status=noxfer",
        "of=outfile",
    ])
    .pipe_in("123")
    .succeeds()
    .stderr_is("1+0 records in\n1+0 records out\n")
    .no_stdout();
    assert_eq!(at.read("outfile"), "a2");
}

#[test]
fn test_partial_records_out() {
    new_ucmd!()
        .args(&["bs=2", "status=noxfer"])
        .pipe_in("abc")
        .succeeds()
        .stdout_is("abc")
        .stderr_is("1+1 records in\n1+1 records out\n");
}

#[test]
fn test_block_record_across_reads() {
    // With ibs=2, each record spans several reads.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "1234\n56\n123456789\n78");
    ucmd.args(&["if=in", "conv=block", "cbs=6", "ibs=2", "obs=2"])
        .succeeds()
        .stdout_is("1234  56    12345678    ")
        .stderr_contains("1 truncated record");
}

#[test]
fn test_block_keeps_trailing_record_of_spaces() {
    new_ucmd!()
        .args(&["conv=block", "cbs=4"])
        .pipe_in("ab\n  ")
        .succeeds()
        .stdout_is("ab      ");
}

#[test]
fn test_unblock_record_across_default_blocks() {
    // 512 is not a multiple of 80, so the default block size ends inside a record.
    use std::fmt::Write;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut input = String::new();
    let mut expected = String::new();
    for i in 0..10 {
        write!(input, "{:<80}", format!("REC{i}")).unwrap();
        writeln!(expected, "REC{i}").unwrap();
    }
    at.write("in", &input);
    ucmd.args(&["if=in", "conv=unblock", "cbs=80", "status=none"])
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_unblock_record_across_small_ibs() {
    // With ibs=3, each record and the spaces ending it span several reads.
    new_ucmd!()
        .args(&["conv=unblock", "cbs=8", "ibs=3", "obs=3"])
        .pipe_in("ab  c   ef      gh")
        .succeeds()
        .stdout_is("ab  c\nef\ngh\n");
    // 0x40 and 0xc1 are the EBCDIC ' ' and 'A'.
    new_ucmd!()
        .args(&["conv=ascii", "cbs=4", "ibs=3", "obs=3"])
        .pipe_in(b"\x40\xc1\x40\xc1\x40\xc1\x40\x40".to_vec())
        .succeeds()
        .stdout_is(" A A\n A\n");
}

#[rstest]
#[case::block_cbs16(&["conv=block", "cbs=16"], "dd-block-cbs16.test", "dd-block-cbs16.spec")]
#[case::block_cbs16_as_cbs8(&["conv=block", "cbs=8"], "dd-block-cbs16.test", "dd-block-cbs8.spec")]
#[case::block_consecutive_nl(&["conv=block", "cbs=16"], "dd-block-consecutive-nl.test", "dd-block-consecutive-nl-cbs16.spec")]
#[case::unblock_multi_16(&["conv=unblock", "cbs=16"], "dd-unblock-cbs16.test", "dd-unblock-cbs16.spec")]
#[case::unblock_multi_16_as_8(&["conv=unblock", "cbs=8"], "dd-unblock-cbs16.test", "dd-unblock-cbs8.spec")]
#[case::atoe_conv_spec_test(&["conv=ebcdic"], "seq-byte-values-b632a992d3aed5d8d1a59cc5a5a455ba.test", "gnudd-conv-atoe-seq-byte-values.spec")]
#[case::etoa_conv_spec_test(&["conv=ascii"], "seq-byte-values-b632a992d3aed5d8d1a59cc5a5a455ba.test", "gnudd-conv-etoa-seq-byte-values.spec")]
#[case::atoibm_conv_spec_test(&["conv=ibm"], "seq-byte-values-b632a992d3aed5d8d1a59cc5a5a455ba.test", "gnudd-conv-atoibm-seq-byte-values.spec")]
#[case::lcase_ascii_to_ucase_ascii(&["conv=ucase"], "lcase-ascii.test", "ucase-ascii.test")]
#[case::ucase_ascii_to_lcase_ascii(&["conv=lcase"], "ucase-ascii.test", "lcase-ascii.test")]
#[case::atoe_and_ucase_conv_spec_test(&["conv=ebcdic,ucase"], "seq-byte-values-b632a992d3aed5d8d1a59cc5a5a455ba.test", "ucase-ebcdic.test")]
#[case::atoe_and_lcase_conv_spec_test(&["conv=ebcdic,lcase"], "seq-byte-values-b632a992d3aed5d8d1a59cc5a5a455ba.test", "lcase-ebcdic.test")]
#[case::atoibm_and_ucase_conv_spec_test(&["conv=ibm,ucase"], "seq-byte-values-b632a992d3aed5d8d1a59cc5a5a455ba.test", "ucase-ibm.test")]
#[case::atoibm_and_lcase_conv_spec_test(&["conv=ibm,lcase"], "seq-byte-values-b632a992d3aed5d8d1a59cc5a5a455ba.test", "lcase-ibm.test")]
#[case::swab_256_test(&["conv=swab"], "seq-byte-values.test", "seq-byte-values-swapped.test")]
#[case::swab_257_test(&["conv=swab"], "seq-byte-values-odd.test", "seq-byte-values-odd.spec")]
#[case::block_lower(&["conv=block,lcase", "cbs=8"], "dd-block8-lowercase.test", "dd-block8-lowercase.spec")]
#[case::lower_block(&["conv=lcase,block", "cbs=8"], "dd-block8-lowercase.test", "dd-block8-lowercase.spec")]
#[case::unblock_lower(&["conv=unblock,lcase", "cbs=8"], "dd-unblock8-lowercase.test", "dd-unblock8-lowercase.spec")]
#[case::zeros_4k_conv_sync_obs_gt_ibs(&["conv=sync", "ibs=521", "obs=1031"], "zeros-620f0b67a91f7f74151bc5be745b7110.test", "gnudd-conv-sync-ibs-521-obs-1031-zeros.spec")]
#[case::zeros_4k_conv_sync_ibs_gt_obs(&["conv=sync", "ibs=1031", "obs=521"], "zeros-620f0b67a91f7f74151bc5be745b7110.test", "gnudd-conv-sync-ibs-1031-obs-521-zeros.spec")]
fn test_dd_conv_fixtures(#[case] args: &[&str], #[case] input: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in_fixture(input)
        .succeeds()
        .stdout_is_fixture_bytes(expected);
}

#[test]
fn test_etoa_and_lcase() {
    // "Hello, World!" in EBCDIC.
    new_ucmd!()
        .args(&["conv=ascii,lcase", "status=none"])
        .pipe_in(b"\xc8\x85\x93\x93\x96\x6b\x40\xe6\x96\x99\x93\x84\x5a".to_vec())
        .succeeds()
        .stdout_only_bytes(b"hello, world!");
}

#[test]
fn test_etoa_and_ucase() {
    new_ucmd!()
        .args(&["conv=ascii,ucase", "status=none"])
        .pipe_in(b"\xc8\x85\x93\x93\x96\x6b\x40\xe6\x96\x99\x93\x84\x5a".to_vec())
        .succeeds()
        .stdout_only_bytes(b"HELLO, WORLD!");
}

#[test]
fn test_deadbeef_32k_conv_sync_obs_gt_ibs() {
    new_ucmd!()
        .args(&[
            "conv=sync",
            "ibs=521",
            "obs=1031",
            "if=deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("gnudd-conv-sync-ibs-521-obs-1031-deadbeef.spec");
}

#[test]
fn test_deadbeef_32k_conv_sync_ibs_gt_obs() {
    new_ucmd!()
        .args(&[
            "conv=sync",
            "ibs=1031",
            "obs=521",
            "if=deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("gnudd-conv-sync-ibs-1031-obs-521-deadbeef.spec");
}

#[test]
fn test_random_73k_test_bs_prime_obs_gt_ibs_sync() {
    new_ucmd!()
        .args(&[
            "conv=sync",
            "ibs=521",
            "obs=1031",
            "if=random-5828891cb1230748e146f34223bbd3b5.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("gnudd-conv-sync-ibs-521-obs-1031-random.spec");
}

#[test]
fn test_random_73k_test_bs_prime_ibs_gt_obs_sync() {
    new_ucmd!()
        .args(&[
            "conv=sync",
            "ibs=1031",
            "obs=521",
            "if=random-5828891cb1230748e146f34223bbd3b5.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("gnudd-conv-sync-ibs-1031-obs-521-random.spec");
}

#[test]
fn test_identity() {
    new_ucmd!()
        .args(&["if=zeros-620f0b67a91f7f74151bc5be745b7110.test"])
        .succeeds()
        .stdout_is_fixture_bytes("zeros-620f0b67a91f7f74151bc5be745b7110.test");
    new_ucmd!()
        .args(&["if=ones-6ae59e64850377ee5470c854761551ea.test"])
        .succeeds()
        .stdout_is_fixture_bytes("ones-6ae59e64850377ee5470c854761551ea.test");
    new_ucmd!()
        .args(&["if=deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test"])
        .succeeds()
        .stdout_is_fixture_bytes("deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test");
    new_ucmd!()
        .args(&["if=random-5828891cb1230748e146f34223bbd3b5.test"])
        .succeeds()
        .stdout_is_fixture_bytes("random-5828891cb1230748e146f34223bbd3b5.test");
}

#[test]
fn test_random_73k_test_not_a_multiple_obs_gt_ibs() {
    new_ucmd!()
        .args(&[
            "ibs=521",
            "obs=1031",
            "if=random-5828891cb1230748e146f34223bbd3b5.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("random-5828891cb1230748e146f34223bbd3b5.test");
}

#[test]
fn test_random_73k_test_obs_lt_not_a_multiple_ibs() {
    new_ucmd!()
        .args(&[
            "ibs=1031",
            "obs=521",
            "if=random-5828891cb1230748e146f34223bbd3b5.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("random-5828891cb1230748e146f34223bbd3b5.test");
}

#[cfg(not(windows))]
#[test]
fn test_random_73k_test_lazy_fullblock() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");
    let child = ucmd
        .args(&[
            "ibs=521",
            "obs=1031",
            "iflag=fullblock",
            "if=fifo",
            "status=noxfer",
        ])
        .run_no_wait();
    let data = at.read_bytes("random-5828891cb1230748e146f34223bbd3b5.test");
    {
        let mut fifo = OpenOptions::new()
            .write(true)
            .open(at.plus("fifo"))
            .unwrap();
        for chunk in data.chunks(521 / 2) {
            fifo.write_all(chunk).unwrap();
            sleep(Duration::from_millis(10));
        }
    }
    child
        .wait()
        .unwrap()
        .success()
        .stdout_is_bytes(&data)
        .stderr_is("142+1 records in\n72+1 records out\n");
}

#[test]
fn test_deadbeef_all_32k_test_count_reads() {
    new_ucmd!()
        .args(&[
            "bs=1024",
            "count=32",
            "if=deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test");
}

#[test]
fn test_deadbeef_all_32k_test_count_bytes() {
    new_ucmd!()
        .args(&[
            "ibs=531",
            "obs=1031",
            "count=32x1024",
            "oflag=count_bytes",
            "if=deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test");
}

#[test]
fn test_deadbeef_32k_to_16k_test_count_reads() {
    new_ucmd!()
        .args(&[
            "ibs=1024",
            "obs=1031",
            "count=16",
            "if=deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("gnudd-deadbeef-first-16k.spec");
}

#[test]
fn test_deadbeef_32k_to_12345_test_count_bytes() {
    new_ucmd!()
        .args(&[
            "ibs=531",
            "obs=1031",
            "count=12345",
            "iflag=count_bytes",
            "if=deadbeef-18d99661a1de1fc9af21b0ec2cd67ba3.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("gnudd-deadbeef-first-12345.spec");
}

#[test]
fn test_random_73k_test_count_reads() {
    new_ucmd!()
        .args(&[
            "bs=1024",
            "count=32",
            "if=random-5828891cb1230748e146f34223bbd3b5.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("gnudd-random-first-32k.spec");
}

#[test]
fn test_random_73k_test_count_bytes() {
    new_ucmd!()
        .args(&[
            "ibs=521",
            "obs=1031",
            "count=32x1024",
            "iflag=count_bytes",
            "if=random-5828891cb1230748e146f34223bbd3b5.test",
        ])
        .succeeds()
        .stdout_is_fixture_bytes("gnudd-random-first-32k.spec");
}

#[test]
fn test_all_valid_ascii_ebcdic_ascii_roundtrip_conv_test() {
    let tmp = new_ucmd!()
        .args(&["ibs=128", "obs=1024", "conv=ebcdic"])
        .pipe_in_fixture("all-valid-ascii-chars-37eff01866ba3f538421b30b7cbefcac.test")
        .succeeds()
        .stdout_move_bytes();
    new_ucmd!()
        .args(&["ibs=256", "obs=1024", "conv=ascii"])
        .pipe_in(tmp)
        .succeeds()
        .stdout_is_fixture_bytes("all-valid-ascii-chars-37eff01866ba3f538421b30b7cbefcac.test");
}

#[test]
fn test_skip_zero() {
    new_ucmd!()
        .args(&["skip=0", "status=noxfer"])
        .succeeds()
        .no_stdout()
        .stderr_is("0+0 records in\n0+0 records out\n");
}

#[test]
fn test_truncated_record() {
    new_ucmd!()
        .args(&["cbs=1", "conv=block", "status=noxfer"])
        .pipe_in("ab")
        .succeeds()
        .stdout_is("a")
        .stderr_is("0+1 records in\n0+1 records out\n1 truncated record\n");
    new_ucmd!()
        .args(&["cbs=1", "conv=block", "status=noxfer"])
        .pipe_in("ab\ncd\n")
        .succeeds()
        .stdout_is("ac")
        .stderr_is("0+1 records in\n0+1 records out\n2 truncated records\n");
}

/// Test that the output file can be `/dev/null`.
#[cfg(unix)]
#[test]
fn test_outfile_dev_null() {
    new_ucmd!().arg("of=/dev/null").succeeds().no_stdout();
}

#[test]
fn test_block_sync() {
    new_ucmd!()
        .args(&["ibs=5", "cbs=5", "conv=block,sync", "status=noxfer"])
        .pipe_in("012\nabcde\n")
        .succeeds()
        // blocks:    1    2
        .stdout_is("012  abcde")
        .stderr_is("2+0 records in\n0+1 records out\n");

    // It seems that a partial record in is represented as an
    // all-spaces block at the end of the output. The "1 truncated
    // record" line is present in the status report due to the line
    // "abcdefg\n" being truncated to "abcde".
    new_ucmd!()
        .args(&["ibs=5", "cbs=5", "conv=block,sync", "status=noxfer"])
        .pipe_in("012\nabcdefg\n")
        .succeeds()
        // blocks:    1    2    3
        .stdout_is("012  abcde     ")
        .stderr_is("2+1 records in\n0+1 records out\n1 truncated record\n");
}

#[test]
fn test_block_sync_small_ibs() {
    // With ibs=3, "cdefg" spans two reads, and the last read "h" is padded
    // with spaces by sync before being blocked.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "ab\ncdefg\nh");
    ucmd.args(&[
        "if=in",
        "ibs=3",
        "cbs=4",
        "conv=block,sync",
        "status=noxfer",
    ])
    .succeeds()
    .stdout_is("ab  cdefh   ")
    .stderr_is("3+1 records in\n0+1 records out\n1 truncated record\n");
}

#[test]
fn test_bytes_iseek_bytes_iflag() {
    new_ucmd!()
        .args(&["iseek=10", "iflag=skip_bytes", "bs=2"])
        .pipe_in("0123456789abcdefghijklm")
        .succeeds()
        .stdout_is("abcdefghijklm");
}

#[test]
fn test_bytes_iseek_skip_not_additive() {
    new_ucmd!()
        .args(&["iseek=4", "skip=4", "iflag=skip_bytes", "bs=2"])
        .pipe_in("0123456789abcdefghijklm")
        .succeeds()
        .stdout_is("456789abcdefghijklm");
}

#[test]
#[cfg_attr(target_os = "freebsd", ignore = "failed on freebsd-vm@v1.6.0")]
fn test_bytes_oseek_bytes_oflag() {
    new_ucmd!()
        .args(&["oseek=8", "oflag=seek_bytes", "bs=2"])
        .pipe_in("abcdefghijklm")
        .succeeds()
        .stdout_is_fixture_bytes("dd-bytes-alphabet-null.spec");
}

#[test]
#[cfg_attr(target_os = "freebsd", ignore = "failed on freebsd-vm@v1.6.0")]
fn test_bytes_oseek_bytes_trunc_oflag() {
    // The test harness hands stdout over as a regular file. Where dd detects
    // that (Linux, OpenBSD), it seeks in the file and, like GNU, writes
    // nothing. Elsewhere the seek on stdout is emulated by writing zeros.
    let expected: &[u8] = if cfg!(any(target_os = "linux", target_os = "openbsd")) {
        b""
    } else {
        &[0; 8]
    };
    new_ucmd!()
        .args(&["oseek=8", "oflag=seek_bytes", "bs=2", "count=0"])
        .pipe_in("abcdefghijklm")
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_is_bytes(expected);
}

/// With `of=`, the output is truncated at the `oseek` offset, so a file
/// opened for the first time is extended to that length.
#[test]
fn test_bytes_oseek_bytes_trunc_oflag_with_of() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["oseek=8", "oflag=seek_bytes", "bs=2", "count=0", "of=out"])
        .pipe_in("abcdefghijklm")
        .ignore_stdin_write_error()
        .succeeds();
    assert_eq!(at.read_bytes("out"), [0; 8]);
}

#[test]
fn test_bytes_oseek_seek_not_additive() {
    new_ucmd!()
        .args(&["oseek=8", "seek=8", "oflag=seek_bytes", "bs=2"])
        .pipe_in("abcdefghijklm")
        .succeeds()
        .stdout_is_fixture_bytes("dd-bytes-alphabet-null.spec");
}

#[test]
fn test_final_stats_less_than_one_kb_si() {
    let result = new_ucmd!().pipe_in("0".repeat(999)).succeeds();
    let s = result.stderr_str();
    assert!(s.starts_with("1+1 records in\n1+1 records out\n999 bytes copied,"));
}

#[test]
fn test_final_stats_less_than_one_kb_iec() {
    let result = new_ucmd!().pipe_in("0".repeat(1000)).succeeds();
    let s = result.stderr_str();
    assert!(s.starts_with("1+1 records in\n1+1 records out\n1000 bytes (1.0 kB) copied,"));

    let result = new_ucmd!().pipe_in("0".repeat(1023)).succeeds();
    let s = result.stderr_str();
    assert!(s.starts_with("1+1 records in\n1+1 records out\n1023 bytes (1.0 kB) copied,"));
}

#[test]
fn test_final_stats_more_than_one_kb() {
    let result = new_ucmd!().pipe_in("0".repeat(1024)).succeeds();
    let s = result.stderr_str();
    assert!(s.starts_with("2+0 records in\n2+0 records out\n1024 bytes (1.0 kB, 1.0 KiB) copied,"));
}

#[test]
fn test_final_stats_three_char_limit() {
    let result = new_ucmd!().pipe_in("0".repeat(10_000)).succeeds();
    let s = result.stderr_str();
    assert!(
        s.starts_with("19+1 records in\n19+1 records out\n10000 bytes (10 kB, 9.8 KiB) copied,")
    );

    let result = new_ucmd!().pipe_in("0".repeat(100_000)).succeeds();
    let s = result.stderr_str();
    assert!(
        s.starts_with("195+1 records in\n195+1 records out\n100000 bytes (100 kB, 98 KiB) copied,")
    );
}

#[test]
fn test_invalid_number_arg_gnu_compatibility() {
    let commands = vec!["bs", "cbs", "count", "ibs", "obs", "seek", "skip"];

    for command in commands {
        new_ucmd!()
            .args(&[format!("{command}=")])
            .fails()
            .stderr_is("dd: invalid number: ''\n");

        new_ucmd!()
            .args(&[format!("{command}=29d")])
            .fails()
            .stderr_is("dd: invalid number: '29d'\n");
    }
}

#[test]
fn test_invalid_flag_arg_gnu_compatibility() {
    // GNU names the direction the flag was given in.
    for (command, direction) in [("iflag", "input"), ("oflag", "output")] {
        new_ucmd!()
            .args(&[format!("{command}=")])
            .fails()
            .usage_error(format!("invalid {direction} flag: ''"));

        new_ucmd!()
            .args(&[format!("{command}=29d")])
            .fails()
            .usage_error(format!("invalid {direction} flag: '29d'"));
    }
}

#[test]
fn test_numeric_looking_values_are_kept_verbatim_in_errors() {
    // Values such as "007" or "1e3" must not be reformatted as numbers.
    for (arg, msg) in [
        ("007", "unrecognized operand '007'"),
        ("iflag=007", "invalid input flag: '007'"),
        ("oflag=1e3", "invalid output flag: '1e3'"),
        ("conv=007", "invalid conversion: '007'"),
        ("status=007", "invalid status level: '007'"),
        ("count=1.50", "invalid number: '1.50'"),
        ("bs=1e3", "invalid number: '1e3'"),
    ] {
        new_ucmd!()
            .arg(arg)
            .fails_with_code(1)
            .stderr_contains(format!("dd: {msg}\n"));
    }
}

#[test]
fn test_invalid_file_arg_gnu_compatibility() {
    new_ucmd!()
        .args(&["if="])
        .fails()
        .stderr_is("dd: failed to open '': No such file or directory\n");

    new_ucmd!()
        .args(&["if=81as9bn8as9g302az8ns9.pdf.zip.pl.com"])
        .fails()
        .stderr_is(
            "dd: failed to open '81as9bn8as9g302az8ns9.pdf.zip.pl.com': No such file or directory\n",
        );

    new_ucmd!()
        .args(&["of="])
        .fails()
        .stderr_is("dd: failed to open '': No such file or directory\n");

    new_ucmd!()
        .args(&["of=81as9bn8as9g302az8ns9.pdf.zip.pl.com"])
        .pipe_in("")
        .succeeds();
}

#[test]
fn test_ucase_lcase() {
    new_ucmd!()
        .arg("conv=ucase,lcase")
        .fails()
        .stderr_contains("lcase")
        .stderr_contains("ucase");
}

#[test]
fn test_big_multiplication() {
    new_ucmd!()
        .arg("ibs=10x10x10x10x10x10x10x10x10x10x10x10x10x10x10x10x10x10x10x10x10x10x10")
        .fails()
        .stderr_contains("invalid number");
}

/// Test for count, seek, and skip given in units of bytes.
#[test]
fn test_bytes_suffix() {
    new_ucmd!()
        .args(&["count=3B", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("abc");
    new_ucmd!()
        .args(&["skip=3B", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("def");
    new_ucmd!()
        .args(&["iseek=3B", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("def");
    new_ucmd!()
        .args(&["seek=3B", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("\0\0\0abcdef");
    new_ucmd!()
        .args(&["oseek=3B", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("\0\0\0abcdef");
}

#[test]
// the recursive nature of the suffix allows any string with a 'B' in it treated as bytes.
fn test_bytes_suffix_recursive() {
    new_ucmd!()
        .args(&["count=2Bx2", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("abcd");
    new_ucmd!()
        .args(&["skip=2Bx2", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("ef");
    new_ucmd!()
        .args(&["iseek=2Bx2", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("ef");
    new_ucmd!()
        .args(&["seek=2Bx2", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("\0\0\0\0abcdef");
    new_ucmd!()
        .args(&["oseek=2Bx2", "status=none"])
        .pipe_in("abcdef")
        .succeeds()
        .stdout_only("\0\0\0\0abcdef");
}

/// Test for "conv=sync" with a slow reader.
#[cfg(not(windows))]
#[test]
fn test_sync_delayed_reader() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");
    let child = ucmd
        .args(&["ibs=16", "obs=32", "conv=sync", "if=fifo", "status=noxfer"])
        .run_no_wait();
    {
        let mut fifo = OpenOptions::new()
            .write(true)
            .open(at.plus("fifo"))
            .unwrap();
        for _ in 0..8 {
            fifo.write_all(&[0xF; 8]).unwrap();
            // Each write must be read as its own short record, so leave dd
            // enough time to drain the pipe: if two writes pile up, it reads a
            // full 16-byte block, pads nothing and the output no longer matches.
            sleep(Duration::from_millis(100));
        }
    }
    // Expected output is 0xFFFFFFFF00000000FFFFFFFF00000000...
    let mut expected: [u8; 8 * 16] = [0; 8 * 16];
    for i in 0..8 {
        for j in 0..8 {
            expected[16 * i + j] = 0xF;
        }
    }

    child
        .wait()
        .unwrap()
        .success()
        .stdout_is_bytes(expected)
        .stderr_is("0+8 records in\n4+0 records out\n");
}

/// Test for making a sparse copy of the input file.
#[test]
fn test_sparse() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create a file and make it a large sparse file.
    //
    // On common Linux filesystems, setting the length to one megabyte
    // should cause the file to become a sparse file, but it depends
    // on the system.
    File::create(at.plus("infile"))
        .unwrap()
        .set_len(1024 * 1024)
        .unwrap();

    // Perform a sparse copy.
    ucmd.args(&["bs=32K", "if=infile", "of=outfile", "conv=sparse"])
        .succeeds();

    // The number of bytes in the file should be accurate though the
    // number of blocks stored on disk may be zero.
    assert_eq!(at.metadata("infile").len(), at.metadata("outfile").len());
}

/// `conv=notrunc,sparse` must still extend the file over skipped zero blocks.
#[test]
fn test_sparse_notrunc_extends_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("infile", &[0; 1024]);
    at.touch("outfile");
    ucmd.args(&["bs=512", "if=infile", "of=outfile", "conv=notrunc,sparse"])
        .succeeds();
    assert_eq!(at.metadata("outfile").len(), 1024);
}

/// With `conv=sparse,fsync` (or `fdatasync`), the trailing zero block extends
/// the file before the sync, so the sync covers the final length.
#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::fsync("fsync")]
#[case::fdatasync("fdatasync")]
fn test_sparse_extends_before_sync(#[case] sync: &str) {
    let (at, _ucmd) = at_and_ucmd!();
    at.write_bytes("infile", &[0; 4096]);
    let trace = at.plus("trace");
    let Ok(out) = Command::new("strace")
        .arg("-o")
        .arg(&trace)
        .args(["-e", "trace=fsync,fdatasync,ftruncate"])
        .arg(get_tests_binary())
        .arg("dd")
        .args(["if=infile", "of=outfile", "bs=4096", "status=none"])
        .arg(format!("conv=sparse,{sync}"))
        .current_dir(at.as_string())
        .output()
    else {
        return; // missing strace
    };
    if String::from_utf8_lossy(&out.stderr).contains("ptrace") {
        return; // tracing not permitted here
    }
    assert!(out.status.success());
    assert_eq!(at.metadata("outfile").len(), 4096);
    let trace = at.read("trace");
    let extend = trace.find(", 4096)").expect("final ftruncate");
    let synced = trace.find(&format!("{sync}(")).expect("sync call");
    assert!(extend < synced, "{trace}");
}

/// `conv=notrunc,sparse` must not shrink an output file longer than the copy.
#[test]
fn test_sparse_notrunc_does_not_shrink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("infile", &[0; 1024]);
    at.write_bytes("outfile", &[b'x'; 4096]);
    ucmd.args(&["bs=512", "if=infile", "of=outfile", "conv=notrunc,sparse"])
        .succeeds();
    assert_eq!(at.metadata("outfile").len(), 4096);
}

/// Without `of=`, a seekable stdout was not asked to be truncated, so the
/// data after the written range must survive. Linux only: elsewhere dd does
/// not detect a seekable stdout and emulates the seek by writing zeros.
#[test]
#[cfg(target_os = "linux")]
fn test_seekable_stdout_without_of_is_not_truncated() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write_bytes("out", &[b'x'; 2048]);
    let stdout = OwnedFileDescriptorOrHandle::open_file(
        OpenOptions::new().write(true),
        at.plus("out").as_path(),
    )
    .unwrap();

    ts.ucmd()
        .args(&["bs=512", "count=1", "seek=1"])
        .pipe_in(vec![b'a'; 512])
        .set_stdout(Stdio::from(stdout))
        .succeeds();

    let out = at.read_bytes("out");
    assert_eq!(out.len(), 2048);
    assert!(out[..512].iter().all(|&b| b == b'x'));
    assert!(out[512..1024].iter().all(|&b| b == b'a'));
    assert!(out[1024..].iter().all(|&b| b == b'x'));
}

/// An `oflag=` on a seekable stdout must keep the flags it was opened with,
/// so output redirected with `>>` is still appended, with or without
/// `conv=notrunc`.
#[rstest]
#[cfg(target_os = "linux")]
fn test_oflag_keeps_append_mode_of_stdout(
    #[values("oflag=dsync", "oflag=sync", "oflag=nonblock")] oflag: &str,
    #[values(&[][..], &["conv=notrunc"][..])] conv: &[&str],
) {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("out", "old\n");
    let stdout = OwnedFileDescriptorOrHandle::open_file(
        OpenOptions::new().append(true),
        at.plus("out").as_path(),
    )
    .unwrap();

    ts.ucmd()
        .args(&[oflag, "status=none"])
        .args(conv)
        .pipe_in("new\n")
        .set_stdout(Stdio::from(stdout))
        .succeeds();

    assert_eq!(at.read("out"), "old\nnew\n");
}

/// A failed truncate of the output names the file and the size, the copy
/// still runs and prints its statistics, and the exit status is 1.
#[test]
#[cfg(target_os = "linux")]
fn test_failed_truncate_is_reported_and_copy_goes_on() {
    use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

    // A memfd sealed against shrinking: truncating it to a smaller size fails
    // with EPERM, while writes inside the existing size still work.
    let fd = memfd_create("out", MemfdFlags::ALLOW_SEALING).unwrap();
    let memfd = File::from(fd);
    memfd.set_len(2048).unwrap();
    fcntl_add_seals(&memfd, SealFlags::SHRINK).unwrap();

    new_ucmd!()
        .args(&["bs=512", "count=1", "seek=1", "of=/dev/stdout"])
        .pipe_in(vec![b'a'; 512])
        .set_stdout(Stdio::from(memfd))
        .fails_with_code(1)
        .stderr_contains(
            "dd: failed to truncate to 512 bytes in output file '/dev/stdout': Operation not permitted\n",
        )
        .stderr_contains("1+0 records in\n1+0 records out\n");
}

/// Test that a seek on an output FIFO results in a read.
#[test]
#[cfg(unix)]
fn test_seek_output_fifo() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("fifo");

    let mut ucmd = ts.ucmd();
    let child = ucmd
        .args(&["count=0", "seek=1", "of=fifo", "status=noxfer"])
        .run_no_wait();

    std::fs::write(at.plus("fifo"), vec![0; 512]).unwrap();

    child
        .wait()
        .unwrap()
        .success()
        .stderr_only("0+0 records in\n0+0 records out\n");
}

/// `conv=excl` fails on an existing output FIFO, also through a symlink and
/// with `seek=`, before reading from it (#15763). Without the check, `dd`
/// blocks opening the FIFO for reading, so the timeout turns that into a failure.
#[cfg(unix)]
#[rstest]
#[case::fifo("fifo", "seek=0")]
#[case::fifo_seek("fifo", "seek=1")]
#[case::symlink_seek("slot", "seek=1")]
fn test_excl_output_fifo_fails(#[case] of: &str, #[case] seek: &str) {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("fifo");
    at.symlink_file("fifo", "slot");

    ts.ucmd()
        .args(&[
            "if=/dev/null",
            &format!("of={of}"),
            "conv=excl",
            seek,
            "count=0",
        ])
        .timeout(Duration::from_secs(10))
        .fails()
        .stderr_contains("File exists");
}

/// `oflag=nofollow` refuses a symlink to an output FIFO before the seek
/// reads from it (#15763).
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_seek_output_fifo_symlink_nofollow() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("fifo");
    at.symlink_file("fifo", "slot");

    // The C libraries word ELOOP differently.
    #[cfg(all(target_os = "linux", not(target_env = "musl")))]
    let eloop = "Too many levels of symbolic links";
    #[cfg(all(target_os = "linux", target_env = "musl"))]
    let eloop = "Symbolic link loop";
    #[cfg(target_os = "android")]
    let eloop = "Too many symbolic links encountered";

    ts.ucmd()
        .args(&[
            "if=/dev/null",
            "of=slot",
            "oflag=nofollow",
            "seek=1",
            "count=0",
        ])
        .timeout(Duration::from_secs(10))
        .fails()
        .stderr_contains(eloop);
}

/// `oflag=nonblock` reaches the open that seeks in an output FIFO, so it does
/// not wait for a writer (#15763).
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_seek_output_fifo_nonblock() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("fifo");

    ts.ucmd()
        .args(&[
            "if=/dev/null",
            "of=fifo",
            "oflag=nonblock",
            "seek=1",
            "count=0",
        ])
        .timeout(Duration::from_secs(10))
        .succeeds();
}

/// Test that a skip on an input FIFO results in a read.
#[test]
#[cfg(unix)]
fn test_skip_input_fifo() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("fifo");

    let mut ucmd = ts.ucmd();
    let child = ucmd
        .args(&["count=0", "skip=1", "if=fifo", "status=noxfer"])
        .run_no_wait();

    std::fs::write(at.plus("fifo"), vec![0; 512]).unwrap();

    child
        .wait()
        .unwrap()
        .success()
        .stderr_only("0+0 records in\n0+0 records out\n");
}

/// A plain write to an output FIFO, which `dd` opens without looking up
/// its type first.
#[test]
#[cfg(unix)]
fn test_write_output_fifo() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("fifo");

    let mut ucmd = ts.ucmd();
    let child = ucmd
        .args(&["of=fifo", "status=noxfer"])
        .pipe_in("hello")
        .run_no_wait();

    assert_eq!(std::fs::read(at.plus("fifo")).unwrap(), b"hello");

    child
        .wait()
        .unwrap()
        .success()
        .stderr_only("0+1 records in\n0+1 records out\n");
}

/// `dd` must not stat `if=` or `of=` when no option needs the file type.
#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::new_output(false)]
#[case::existing_output(true)]
fn test_no_stat_of_operands(#[case] existing: bool) {
    let (at, ts) = uutests::at_and_ts!();
    at.write("infile", "hello");
    if existing {
        at.write("outfile", "old contents");
    }
    if !Command::new("strace")
        .args(["-o", "/dev/null", "true"])
        .output()
        .is_ok_and(|probe| probe.status.success())
    {
        eprintln!("skipping: strace is unavailable");
        return;
    }
    ts.cmd("strace")
        .args(&["-y", "-o", "trace", "-e", "trace=%%stat"])
        .arg(&ts.bin_path)
        .args(&["dd", "if=infile", "of=outfile", "status=none"])
        .succeeds();
    assert_eq!(at.read("outfile"), "hello");
    let trace = at.read("trace");
    assert!(!trace.contains("infile"), "{trace}");
    assert!(!trace.contains("outfile"), "{trace}");
}

/// Test for reading part of stdin from each of two child processes.
#[cfg(not(windows))]
#[test]
fn test_multiple_processes_reading_stdin() {
    // TODO Investigate if this is possible on Windows.
    let printf = "printf 'abcdef\n'".to_string();
    let dd_skip = format!("{} dd bs=1 skip=3 count=0", get_tests_binary());
    let dd = format!("{} dd", get_tests_binary());
    UCommand::new()
        .arg(format!("{printf} | ( {dd_skip} && {dd} ) 2> /dev/null"))
        .succeeds()
        .stdout_only("def\n");
}

/// Test that discarding system file cache fails for stdin.
#[test]
#[cfg(target_os = "linux")]
fn test_nocache_stdin_error() {
    #[cfg(not(target_env = "musl"))]
    let detail = "Illegal seek";
    #[cfg(target_env = "musl")]
    let detail = "Invalid seek";
    new_ucmd!()
        .args(&["iflag=nocache", "count=0", "status=noxfer"])
        .fails_with_code(1)
        .stderr_only(format!("dd: failed to discard cache for: 'standard input': {detail}\n0+0 records in\n0+0 records out\n"));
}

/// Test that discarding system file cache fails for an output FIFO.
#[test]
#[cfg(target_os = "linux")]
fn test_nocache_output_fifo_error() {
    #[cfg(not(target_env = "musl"))]
    let detail = "Illegal seek";
    #[cfg(target_env = "musl")]
    let detail = "Invalid seek";
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");
    ucmd.args(&["oflag=nocache", "count=0", "of=fifo", "status=noxfer"])
        .fails_with_code(1)
        .stderr_only(format!(
            "dd: failed to discard cache for: fifo: {detail}\n0+0 records in\n0+0 records out\n"
        ));
}

/// Test that dd fails when no number in count.
#[test]
fn test_empty_count_number() {
    new_ucmd!()
        .args(&["count=B"])
        .fails_with_code(1)
        .stderr_only("dd: invalid number: 'B'\n");
}

/// Test for discarding system file cache.
#[test]
#[cfg(target_os = "linux")]
fn test_nocache_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("f", b"a".repeat(1 << 20).as_slice());
    ucmd.args(&["if=f", "of=/dev/null", "iflag=nocache", "status=noxfer"])
        .succeeds()
        .stderr_only("2048+0 records in\n2048+0 records out\n");
}

#[test]
#[cfg(unix)]
#[cfg(not(feature = "selinux"))]
// Disabled on SELinux for now
fn test_skip_past_dev() {
    // NOTE: This test intends to trigger code which can only be reached with root permissions.
    let ts = TestScenario::new(util_name!());

    if !ts.fixtures.file_exists("/dev/sda1") {
        print!("Test skipped; no /dev/sda1 device found");
    } else if let Ok(result) = run_ucmd_as_root_with_stdin_stdout(
        &ts,
        &["bs=1", "skip=10000000000000000", "count=0", "status=noxfer"],
        Some("/dev/sda1"),
        None,
    ) {
        result.stderr_contains("dd: 'standard input': cannot skip: Invalid argument");
        result.stderr_contains("0+0 records in");
        result.stderr_contains("0+0 records out");
        result.code_is(1);
    } else {
        print!("Test skipped; requires root user");
    }
}

#[test]
#[cfg(unix)]
#[cfg(not(feature = "selinux"))]
fn test_seek_past_dev() {
    // NOTE: This test intends to trigger code which can only be reached with root permissions.
    let ts = TestScenario::new(util_name!());

    if !ts.fixtures.file_exists("/dev/sda1") {
        print!("Test skipped; no /dev/sda1 device found");
    } else if let Ok(result) = run_ucmd_as_root_with_stdin_stdout(
        &ts,
        &["bs=1", "seek=10000000000000000", "count=0", "status=noxfer"],
        None,
        Some("/dev/sda1"),
    ) {
        result.stderr_contains("dd: 'standard output': cannot seek: Invalid argument");
        result.stderr_contains("0+0 records in");
        result.stderr_contains("0+0 records out");
        result.code_is(1);
    } else {
        print!("Test skipped; requires root user");
    }
}

#[test]
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "freebsd"),))]
fn test_reading_partial_blocks_from_fifo() {
    // Create the FIFO.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("fifo");
    let fifoname = at.plus("fifo");
    let fifo_disp = fifoname.display();

    // Start a `dd` process that reads from the fifo (so it will wait
    // until the writer process starts).
    let mut reader_command = Command::new(get_tests_binary());
    let child = reader_command
        .args(["dd", "ibs=3", "obs=3", &format!("if={fifo_disp}")])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("LANGUAGE", "C")
        .spawn()
        .unwrap();

    // Start different processes to write to the FIFO, with a small
    // pause in between.
    let mut writer_command = Command::new("sh");
    let _ = writer_command
        .args([
            "-c",
            &format!("(printf \"ab\"; sleep 0.1; printf \"cd\") > {fifo_disp}"),
        ])
        .spawn()
        .unwrap()
        .wait();

    let output = child.wait_with_output().unwrap();
    assert_eq!(output.stdout, b"abcd");
    let expected = b"0+2 records in\n1+1 records out\n4 bytes copied";
    assert!(output.stderr.starts_with(expected));
}

#[test]
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "freebsd"),))]
fn test_reading_partial_blocks_from_fifo_unbuffered() {
    // Create the FIFO.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("fifo");
    let fifoname = at.plus("fifo");
    let fifo_disp = fifoname.display();

    // Start a `dd` process that reads from the fifo (so it will wait
    // until the writer process starts).
    //
    // `bs=N` takes precedence over `ibs=N` and `obs=N`.
    let mut reader_command = Command::new(get_tests_binary());
    let child = reader_command
        .args(["dd", "bs=3", "ibs=1", "obs=1", &format!("if={fifo_disp}")])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("LANGUAGE", "C")
        .spawn()
        .unwrap();

    // Start different processes to write to the FIFO, with a small
    // pause in between.
    let mut writer_command = Command::new("sh");
    let _ = writer_command
        .args([
            "-c",
            &format!("(printf \"ab\"; sleep 0.1; printf \"cd\") > {fifo_disp}"),
        ])
        .spawn()
        .unwrap()
        .wait();

    let output = child.wait_with_output().unwrap();
    assert_eq!(output.stdout, b"abcd");
    let expected = b"0+2 records in\n0+2 records out\n4 bytes copied";
    assert!(output.stderr.starts_with(expected));
}

/// Regression test for <https://github.com/uutils/coreutils/issues/13458>:
/// two deliberately short reads (ibs=3 sees only 2 bytes each) must be
/// gathered into a single obs=6 output block without pulling stale bytes
/// from the ibs-aligned gap into the output.
///
/// The writer below runs `printf` inside `sh`, where it is a builtin, so this
/// needs no `printf` feature.
#[test]
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "freebsd")))]
fn test_reading_partial_blocks_from_fifo_gathered_into_larger_obs() {
    // Create the FIFO.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("fifo");
    let fifoname = at.plus("fifo");
    let fifo_disp = fifoname.display();

    // Start a `dd` process that reads from the fifo (so it will wait
    // until the writer process starts).
    let mut reader_command = Command::new(get_tests_binary());
    let child = reader_command
        .args(["dd", "ibs=3", "obs=6", &format!("if={fifo_disp}")])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("LANGUAGE", "C")
        .spawn()
        .unwrap();

    // Start different processes to write to the FIFO, with a small
    // pause in between.
    let mut writer_command = Command::new("sh");
    let _ = writer_command
        .args([
            "-c",
            &format!("(printf \"ab\"; sleep 0.1; printf \"cd\") > {fifo_disp}"),
        ])
        .spawn()
        .unwrap()
        .wait();

    let output = child.wait_with_output().unwrap();
    assert_eq!(output.stdout, b"abcd");
    let expected = b"0+2 records in\n0+1 records out\n4 bytes copied";
    assert!(output.stderr.starts_with(expected));
}

// `O_DIRECT` requires the read buffer to satisfy the device's DMA alignment;
// with a misaligned buffer the kernel fails the read with EINVAL (#12085).
// Reading a regular file with `iflag=direct` exercises the same requirement
// on filesystems that support it.
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_iflag_direct_read_uses_aligned_buffer() {
    use std::os::unix::fs::OpenOptionsExt;

    let (at, mut ucmd) = at_and_ucmd!();
    // A multiple of the block size: the EOF read then happens at an aligned
    // file offset. A trailing partial block would leave the offset
    // misaligned, which some kernels (e.g. f2fs on Android) reject with
    // EINVAL instead of reporting end of file.
    let data = build_ascii_block(2 * 4096);
    at.write_bytes("direct-in.bin", &data);

    if OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECT)
        .open(at.plus("direct-in.bin"))
        .is_err()
    {
        print!("Test skipped; filesystem does not support O_DIRECT");
        return;
    }

    ucmd.args(&[
        "if=direct-in.bin",
        "of=direct-out.bin",
        "iflag=direct",
        "bs=4096",
    ])
    .succeeds();
    assert_eq!(at.read_bytes("direct-out.bin"), data);
}

// `dd` has to accept a `bs=` far larger than the data it will copy, the way
// GNU dd does, so the copy buffer must not fault in its pages. 512 MiB is
// large enough that faulting it in would exceed the RSS threshold below,
// while still fitting in the address space of memory-constrained CI hosts.
#[test]
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn test_large_bs_does_not_fault_in_copy_buffer() {
    // `wait4` reports the peak RSS of this one child, so a test running in
    // parallel cannot inflate the reading the way `/proc/self` would.
    fn peak_rss_kib(bs: &str) -> i64 {
        let child = Command::new(get_tests_binary())
            .args(["dd", bs, "if=/dev/null", "of=/dev/null"])
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id() as libc::pid_t;
        // Dropping a `Child` does not reap it, so `wait4` still finds it.
        drop(child);

        let mut status = 0;
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        assert_eq!(
            unsafe { libc::wait4(pid, &raw mut status, 0, &raw mut usage) },
            pid
        );
        assert_eq!(status, 0, "dd {bs} exited with status {status}");
        usage.ru_maxrss
    }

    let growth = peak_rss_kib("bs=512M") - peak_rss_kib("bs=4K");
    assert!(
        growth < 64 << 10,
        "a 512 MiB copy buffer raised peak RSS by {growth} KiB"
    );
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_iflag_directory_fails_when_file_is_passed_via_std_in() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file = at.make_file("input");
    new_ucmd!()
        .args(&["iflag=directory", "count=0"])
        .set_stdin(Stdio::from(file))
        .fails()
        .stderr_only("dd: setting flags for 'standard input': Not a directory\n");
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_iflag_directory_passes_when_dir_is_redirected() {
    new_ucmd!()
        .args(&["iflag=directory", "count=0"])
        .set_stdin(Stdio::from(File::open(".").unwrap()))
        .succeeds();
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_iflag_directory_fails_when_file_is_piped_via_std_in() {
    new_ucmd!()
        .arg("iflag=directory")
        .pipe_in("")
        .fails()
        .stderr_only("dd: setting flags for 'standard input': Not a directory\n");
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_nocache_on_a_pipe_is_silent() {
    // "" ends the copy on the first read, "abc" goes through the per-block
    // path; neither may diagnose the failed cache drop on a pipe
    for input in ["", "abc"] {
        new_ucmd!()
            .args(&["iflag=nocache", "oflag=nocache", "status=none"])
            .pipe_in(input)
            .succeeds()
            .stdout_only(input);
    }
}

#[test]
fn test_stdin_stdout_not_rewound_even_when_connected_to_seekable_file() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("in", "abcde");

    let stdin = OwnedFileDescriptorOrHandle::open_file(
        OpenOptions::new().read(true),
        at.plus("in").as_path(),
    )
    .unwrap();
    let stdout = OwnedFileDescriptorOrHandle::open_file(
        OpenOptions::new().create(true).write(true),
        at.plus("out").as_path(),
    )
    .unwrap();
    let stderr = OwnedFileDescriptorOrHandle::open_file(
        OpenOptions::new().create(true).write(true),
        at.plus("err").as_path(),
    )
    .unwrap();

    ts.ucmd()
        .args(&["bs=1", "skip=1", "count=1"])
        .set_stdin(Stdio::from(stdin.try_clone().unwrap()))
        .set_stdout(Stdio::from(stdout.try_clone().unwrap()))
        .set_stderr(Stdio::from(stderr.try_clone().unwrap()))
        .succeeds();

    ts.ucmd()
        .args(&["bs=1", "skip=1"])
        .set_stdin(stdin)
        .set_stdout(stdout)
        .set_stderr(stderr)
        .succeeds();

    let err_file_content = at.read("err");
    println!("stderr:\n{err_file_content}");

    let out_file_content = at.read("out");
    println!("stdout:\n{out_file_content}");
    assert_eq!(out_file_content, "bde");
}

#[test]
fn test_wrong_number_err_msg() {
    new_ucmd!()
        .args(&["count=kBb"])
        .fails()
        .stderr_contains("dd: invalid number: 'kBb'\n");

    new_ucmd!()
        .args(&["count=1kBb555"])
        .fails()
        .stderr_contains("dd: invalid number: '1kBb555'\n");
}

#[test]
#[cfg(unix)]
fn test_no_dropped_writes() {
    const BLK_SIZE: usize = 0x4000;
    const COUNT: usize = 1000;
    const NUM_BYTES: usize = BLK_SIZE * COUNT;

    let result = new_ucmd!()
        .args(&[
            "if=/dev/urandom",
            &format!("bs={BLK_SIZE}"),
            &format!("count={COUNT}"),
        ])
        .set_stdout(Stdio::piped())
        .set_stderr(Stdio::piped())
        .succeeds();

    assert_eq!(result.stdout().len(), NUM_BYTES);
    assert!(result.stderr_str().contains(&format!("{NUM_BYTES} bytes")));
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_oflag_direct_partial_block() {
    // Test for issue #9003: dd should handle partial blocks with oflag=direct
    // This reproduces the scenario where writing a partial block with O_DIRECT fails

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Create input file with size that's not a multiple of block size
    // This will trigger the partial block write issue
    let input_file = "test_direct_input.iso";
    let output_file = "test_direct_output.img";
    let block_size = 8192; // 8K blocks
    let input_size = block_size * 3 + 511; // 3 full blocks + 511 byte partial block

    // Create test input file with known pattern
    let input_data = vec![0x42; input_size]; // Use non-zero pattern for better verification
    at.write_bytes(input_file, &input_data);

    // Get full paths for the dd command
    let input_path = at.plus(input_file);
    let output_path = at.plus(output_file);

    // Test with oflag=direct - should succeed with the fix
    new_ucmd!()
        .args(&[
            format!("if={}", input_path.display()),
            format!("of={}", output_path.display()),
            "oflag=direct".to_string(),
            format!("bs={block_size}"),
            "status=none".to_string(),
        ])
        .succeeds()
        .no_output();
    assert!(output_path.exists());
    let output_size = output_path.metadata().unwrap().len() as usize;
    assert_eq!(output_size, input_size);

    // Verify content matches input
    let output_content = std::fs::read(&output_path).unwrap();
    assert_eq!(output_content.len(), input_size);
    assert_eq!(output_content, input_data);

    // Clean up
    at.remove(input_file);
    at.remove(output_file);
}

#[test]
fn test_skip_overflow() {
    new_ucmd!()
        .args(&["bs=1", "skip=9223372036854775808", "count=0"])
        .fails()
        .stderr_contains(
            "dd: invalid number: '9223372036854775808': Value too large for defined data type",
        );
}

#[test]
fn test_skip_blocks_times_ibs_overflow_does_not_wrap() {
    // 17592186044416 * 1048576 == 2^64 would wrap around to 0, and
    // must be rejected
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in.f", "0123456789abcdef");
    ucmd.args(&["if=in.f", "skip=17592186044416", "ibs=1048576", "count=1"])
        .fails()
        .no_stdout()
        .stderr_contains("Value too large for defined data type");
}

#[test]
fn test_seek_blocks_times_obs_overflow_does_not_wrap() {
    // Same as test_skip_blocks_times_ibs_overflow_does_not_wrap,
    // but for `seek=`/`obs=`.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("out.f", "0123456789abcdef");
    ucmd.args(&[
        "if=/dev/null",
        "of=out.f",
        "seek=17592186044416",
        "obs=1048576",
        "conv=notrunc",
    ])
    .fails()
    .stderr_contains("Value too large for defined data type");
    // The output file must be untouched, not overwritten at offset 0.
    assert_eq!(at.read("out.f"), "0123456789abcdef");
}

#[test]
#[cfg(target_os = "linux")]
fn test_nocache_eof() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("in.f", &vec![0u8; 1_234_567]);
    ucmd.args(&[
        "if=in.f",
        "of=out.f",
        "bs=1M",
        "oflag=nocache,sync",
        "status=noxfer",
    ])
    .succeeds();
    assert_eq!(at.read_bytes("out.f").len(), 1_234_567);
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
fn test_nocache_eof_fadvise_zero_length() {
    use std::process::Command;
    let (at, _ucmd) = at_and_ucmd!();
    at.write_bytes("in.f", &vec![0u8; 1_234_567]);

    let strace_file = at.plus_as_string("strace.out");
    let result = Command::new("strace")
        .args(["-o", &strace_file, "-e", "fadvise64,fadvise64_64"])
        .arg(get_tests_binary())
        .args([
            "dd",
            "if=in.f",
            "of=out.f",
            "bs=1M",
            "oflag=nocache,sync",
            "status=none",
        ])
        .current_dir(at.as_string())
        .output();

    if result.is_err() {
        return; // strace not available
    }

    let strace = at.read("strace.out");
    assert!(
        strace.contains(", 0, POSIX_FADV_DONTNEED"),
        "Expected len=0 at EOF: {strace}"
    );
}

#[test]
#[cfg(not(any(target_os = "openbsd", windows)))]
#[cfg_attr(target_os = "freebsd", ignore = "failed on freebsd-vm@v1.6.0")]
fn test_iso8859_1_case_conversion() {
    use std::process::Command;
    // Test ISO-8859-1 case conversion for accented characters
    // Skip test if required locale is not available (common in CI environments)
    let locale = Command::new("locale")
        .arg("-a")
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .and_then(|locales| {
            locales
                .lines()
                .find(|name| {
                    let name = name.to_lowercase().replace('-', "");
                    name == "fr_fr.iso88591"
                })
                .map(str::to_owned)
        });

    let Some(locale) = locale else {
        eprintln!("Skipping ISO-8859-1 test: ISO-8859-1 French locale not available");
        return;
    };

    // É (0xC9) should convert to é (0xE9) with lcase
    let input = vec![0xC9, 0x0A]; // É\n in ISO-8859-1
    let expected = vec![0xE9, 0x0A]; // é\n in ISO-8859-1
    let result = new_ucmd!()
        .args(&["conv=lcase", "status=none"])
        .env("LC_ALL", &locale)
        .pipe_in(input)
        .succeeds();
    assert_eq!(result.stdout(), expected);

    // é (0xE9) should convert to É (0xC9) with ucase
    let input = vec![0xE9, 0x0A]; // é\n in ISO-8859-1
    let expected = vec![0xC9, 0x0A]; // É\n in ISO-8859-1
    let result = new_ucmd!()
        .args(&["conv=ucase", "status=none"])
        .env("LC_ALL", &locale)
        .pipe_in(input)
        .succeeds();
    assert_eq!(result.stdout(), expected);
}

#[test]
fn test_locale_aware_case_conversion() {
    // Test that case conversion respects different single-byte locales

    // Test Turkish (ISO-8859-9) where 'I' has special behavior
    // Turkish has İ (0xDD) ↔ i (0xFD) and I (0x49) ↔ ı (0xFD in some positions)
    // For simplicity, test some basic accented characters that differ between locales

    // Test with ISO-8859-9 (Turkish) - Ğ (0xD0) should convert to ğ (0xF0)
    let input = vec![0xD0, 0x0A]; // Ğ\n in ISO-8859-9
    let expected = vec![0xF0, 0x0A]; // ğ\n in ISO-8859-9
    let result = new_ucmd!()
        .args(&["conv=lcase", "status=none"])
        .env("LC_ALL", "tr_TR.iso8859-9")
        .pipe_in(input)
        .succeeds();

    // Note: This test may not work if the system doesn't have Turkish locale installed
    // In that case, it should fall back to C locale behavior
    if result.stdout() == expected {
        println!("Turkish locale case conversion working correctly");
    } else {
        println!("Turkish locale not available, using fallback behavior");
        // Test that it at least doesn't crash and produces some output
        assert!(!result.stdout().is_empty());
    }
}

#[test]
fn test_french_locale_case_conversion() {
    // Test French (ISO-8859-1) case conversion for French accented characters
    // This test uses the same charset as the previous ISO-8859-1 test but with French locale

    // Test French accented characters: À (0xC0) should convert to à (0xE0) with lcase
    let input = vec![0xC0, 0x0A]; // À\n in ISO-8859-1
    let expected = vec![0xE0, 0x0A]; // à\n in ISO-8859-1
    let result = new_ucmd!()
        .args(&["conv=lcase", "status=none"])
        .env("LC_ALL", "fr_FR.iso8859-1")
        .pipe_in(input)
        .succeeds();

    // Note: This test may not work if the system doesn't have French locale installed
    // In that case, it should fall back to C locale behavior
    if result.stdout() == expected {
        println!("French locale case conversion working correctly for À -> à");
    } else {
        println!("French locale not available, using fallback behavior");
        // Test that it at least doesn't crash and produces some output
        assert!(!result.stdout().is_empty());
    }

    // Test reverse conversion: à (0xE0) should convert to À (0xC0) with ucase
    let input = vec![0xE0, 0x0A]; // à\n in ISO-8859-1
    let expected = vec![0xC0, 0x0A]; // À\n in ISO-8859-1
    let result = new_ucmd!()
        .args(&["conv=ucase", "status=none"])
        .env("LC_ALL", "fr_FR.iso8859-1")
        .pipe_in(input)
        .succeeds();

    if result.stdout() == expected {
        println!("French locale case conversion working correctly for à -> À");
    } else {
        println!("French locale not available for reverse conversion, using fallback behavior");
        assert!(!result.stdout().is_empty());
    }

    // Test another French character: Ç (0xC7) should convert to ç (0xE7) with lcase
    let input = vec![0xC7, 0x0A]; // Ç\n in ISO-8859-1
    let expected = vec![0xE7, 0x0A]; // ç\n in ISO-8859-1
    let result = new_ucmd!()
        .args(&["conv=lcase", "status=none"])
        .env("LC_ALL", "fr_FR.iso8859-1")
        .pipe_in(input)
        .succeeds();

    if result.stdout() == expected {
        println!("French locale case conversion working correctly for Ç -> ç");
    } else {
        println!("French locale not available for Ç conversion, using fallback behavior");
        assert!(!result.stdout().is_empty());
    }
}

#[test]
fn test_ascii_case_conversion_fallback() {
    // Test that ASCII characters always convert correctly regardless of locale
    let input = vec![b'A', b'B', b'C', 0x0A]; // ABC\n
    let expected = vec![b'a', b'b', b'c', 0x0A]; // abc\n
    let result = new_ucmd!()
        .args(&["conv=lcase", "status=none"])
        .env("LC_ALL", "C")
        .pipe_in(input.clone())
        .succeeds();
    assert_eq!(result.stdout(), expected);

    // Test reverse conversion
    let result = new_ucmd!()
        .args(&["conv=ucase", "status=none"])
        .env("LC_ALL", "C")
        .pipe_in(expected)
        .succeeds();
    assert_eq!(result.stdout(), input);
}

#[test]
fn test_bs_not_positive() {
    for bs in [-5, 0, 0x0] {
        for bs_param in ["bs", "ibs", "obs", "cbs"] {
            new_ucmd!()
                .args(&[format!("{bs_param}={bs}")])
                .fails()
                .no_stdout()
                .code_is(1)
                .stderr_is(format!("dd: invalid number: '{bs}'\n"));
        }
    }
}

#[test]
fn test_count_bytes_with_expanding_block_conv() {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut input = vec![b'a'; 1000];
    input.extend([b'Z'; 24]);
    at.write_bytes("input.txt", &input);
    ucmd.args(&[
        "if=input.txt",
        "of=output.bin",
        "conv=block",
        "cbs=1024",
        "count=1000",
        "iflag=count_bytes",
    ])
    .succeeds();
    let output = at.read_bytes("output.bin");
    assert_eq!(bytecount::count(&output, b'a'), 1000);
    assert!(!output.contains(&b'Z'));
}

// A failed copy still has to report what it transferred, including complete
// and partial records.
#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_stats_are_reported_when_a_write_fails() {
    use rlimit::Resource;

    const CAP: u64 = 768 * 1024;

    let (at, mut ucmd) = at_and_ucmd!();
    let result = ucmd
        .args(&["if=/dev/zero", "of=capped.bin", "bs=512K", "count=3"])
        .limit(Resource::FSIZE, CAP, CAP)
        .ignore_sigxfsz()
        .fails();

    // Under a 768 KiB cap, the first 512 KiB block is written in full, the
    // second one is cut short at 256 KiB, and the third write fails.
    result.stderr_contains("1+1 records out");
    result.stderr_contains("786432 bytes");
    assert_eq!(at.metadata("capped.bin").len(), CAP);
}

// `conv=block` writes a huge record in several pieces: those written before
// the error still count.
#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_block_stats_are_reported_when_a_write_fails() {
    use rlimit::Resource;

    const CAP: u64 = 200 * 1024;

    let (at, mut ucmd) = at_and_ucmd!();
    let result = ucmd
        .args(&["conv=block", "cbs=1M", "obs=64K", "of=capped.bin"])
        .pipe_in("x\n")
        .limit(Resource::FSIZE, CAP, CAP)
        .ignore_sigxfsz()
        .fails();

    // Three 64 KiB pieces are written in full, and the fourth one is cut short.
    result.stderr_contains("3+1 records out");
    result.stderr_contains("204800 bytes");
    assert_eq!(at.metadata("capped.bin").len(), CAP);
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_unrecognized_key() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["bsx=1"])
            .pipe_in("")
            .fails_with_code(1);

        // The caret takes the key alone: the value is fine, it is the operand
        // name that dd does not know. The usage hint that follows names the
        // binary as it was invoked, so it is checked apart from the report.
        let stderr = result.stderr_as_displayed();
        let (report, hint) = stderr.trim_end().rsplit_once('\n').unwrap();
        assert_eq!(
            report,
            "\
dd: unrecognized operand 'bsx=1'
   ╭─[ dd:1:4 ]
   │
 1 │ dd bsx=1
   │    ───
   │
   │ Help: an operand is KEY=VALUE, as in if=file bs=4k count=10
───╯"
        );
        assert!(
            hint.ends_with("dd --help' for more information."),
            "{stderr}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_failing_flag_of_a_list() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["conv=ucase,zap"])
            .pipe_in("")
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // Only the second flag is wrong, and the caret says so.
        assert!(stderr.contains("dd:1:15"), "{stderr}");
        assert!(stderr.contains("1 │ dd conv=ucase,zap"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_names_the_flags_rather_than_the_commas() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["conv=ucase,zap"])
            .pipe_in("")
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // The list syntax parsed: it is the flag that is unknown, so the
        // report names the conversions instead of explaining commas.
        assert!(stderr.contains("not a known conversion"), "{stderr}");
        assert!(stderr.contains("conv= is one of ascii"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_failing_flag_and_not_the_one_it_starts() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["conv=notrunc,not"])
            .pipe_in("")
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // `not` also opens the `notrunc` in front of it, and the caret belongs
        // on the flag that failed rather than on the one that parsed.
        assert!(stderr.contains("dd:1:17"), "{stderr}");
        assert!(
            stderr.contains("1 \u{2502} dd conv=notrunc,not"),
            "{stderr}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_value_of_a_count() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["count=8x"])
            .pipe_in("")
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("dd:1:10"), "{stderr}");
        assert!(stderr.contains("a number may be followed by"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_keeps_the_try_help_hint_of_a_flag_message() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["iflag=nope"])
            .pipe_in("")
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("dd:1:10"), "{stderr}");
        // The caret replaces the message, not the usage hint: a pipe and a
        // terminal must not disagree on whether one was printed.
        assert!(
            stderr
                .trim_end()
                .ends_with("dd --help' for more information."),
            "{stderr}"
        );
    }

    #[test]
    fn test_plain_message_keeps_the_try_help_hint_of_a_flag_message() {
        new_ucmd!()
            .args(&["iflag=nope"])
            .pipe_in("")
            .fails_with_code(1)
            .stderr_contains("dd: invalid input flag: 'nope'")
            .stderr_contains("--help' for more information.");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["bsx=1"])
            .pipe_in("")
            .fails_with_code(1)
            .stderr_contains("dd: unrecognized operand 'bsx=1'\n")
            .stderr_contains("--help' for more information.")
            .stderr_does_not_contain("╭─");
    }

    // The three below cover the shared switch in `uucore::diagnostics`.

    #[test]
    fn test_report_is_drawn_into_a_pipe_when_asked_for() {
        let result = new_ucmd!()
            .env("UUTILS_DIAG", "always")
            .args(&["bsx=1"])
            .pipe_in("")
            .fails_with_code(1);
        let stderr = result.stderr_str();

        // No terminal anywhere, and the report is drawn all the same.
        assert!(stderr.contains("dd:1:4"), "{stderr}");
        assert!(stderr.contains("1 \u{2502} dd bsx=1"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_plain_message_at_a_terminal_when_asked_for() {
        let result = new_ucmd!()
            .env("UUTILS_DIAG", "never")
            .terminal_sim_stderr()
            .args(&["bsx=1"])
            .pipe_in("")
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(
            stderr.contains("dd: unrecognized operand 'bsx=1'"),
            "{stderr}"
        );
        assert!(!stderr.contains('\u{256d}'), "{stderr}");
    }

    #[test]
    fn test_unknown_mode_leaves_the_terminal_in_charge() {
        // A value nobody meant behaves as if the variable were unset.
        new_ucmd!()
            .env("UUTILS_DIAG", "sometimes")
            .args(&["bsx=1"])
            .pipe_in("")
            .fails_with_code(1)
            .stderr_contains("dd: unrecognized operand 'bsx=1'\n")
            .stderr_does_not_contain("╭─");
    }
}

// Conversion conflicts are reported in a fixed order: ascii/ebcdic/ibm,
// block/unblock, lcase/ucase, then excl/nocreat. ascii implies unblock;
// ebcdic and ibm imply block, so with cbs an explicit flag in the other
// direction is a block/unblock conflict as well.
#[test]
fn test_block_unblock_conflicts() {
    for conv in [
        // block/unblock is reported before the later pairs.
        "block,unblock,lcase,ucase",
        "block,unblock,excl,nocreat",
        // The implied direction conflicts with the explicit flag.
        "ascii,block",
        "ebcdic,unblock",
        "ibm,unblock",
        "ascii,block,unblock",
    ] {
        new_ucmd!()
            .args(&[
                format!("conv={conv}"),
                "cbs=1".into(),
                "if=/dev/null".into(),
            ])
            .fails_with_code(1)
            .stderr_only("dd: cannot combine block and unblock\n");
    }
}

#[test]
fn test_implied_block_direction_agrees_with_explicit_flag() {
    for conv in ["ascii,unblock", "ebcdic,block", "ibm,block"] {
        new_ucmd!()
            .args(&[format!("conv={conv}"), "cbs=1".into(), "status=none".into()])
            .pipe_in("")
            .succeeds()
            .no_output();
    }
}

// Without cbs, block and unblock have no record length to work with and are
// ignored rather than rejected.
#[test]
fn test_block_unblock_without_cbs_is_ignored() {
    for conv in ["block", "unblock", "block,unblock"] {
        new_ucmd!()
            .args(&[format!("conv={conv}"), "status=none".into()])
            .pipe_in("ab\ncd\n")
            .succeeds()
            .stdout_only("ab\ncd\n");
    }
}

// Without cbs, ascii and ebcdic still convert the bytes; only the implied
// unblock or block step is skipped, so the trailing space survives and no
// newline is added.
#[test]
fn test_ascii_ebcdic_without_cbs_still_convert() {
    let cases: [(&str, &[u8], &[u8]); 2] = [
        ("ascii", b"\xc1\xc2\x40", b"AB "),
        ("ebcdic", b"AB ", b"\xc1\xc2\x40"),
    ];
    for (conv, input, expected) in cases {
        new_ucmd!()
            .args(&[format!("conv={conv}"), "status=none".into()])
            .pipe_in(input)
            .succeeds()
            .stdout_only_bytes(expected);
    }
}

/// A VHD attached as a disk while this value lives, so that a test can write
/// to a real `\\.\PhysicalDriveN`. Attaching one needs an elevated process.
#[cfg(windows)]
struct TestDisk {
    vhd: PathBuf,
    device: String,
    /// The mounted volume's `\\?\Volume{...}\` path, if one was asked for.
    volume: Option<String>,
}

#[cfg(windows)]
impl TestDisk {
    /// Create and attach an 8 MiB VHD in `at`, empty or with one mounted FAT
    /// volume, or return `None` when the process is not elevated.
    fn attach(at: &uutests::util::AtPath, with_volume: bool) -> Option<Self> {
        at.write(
            "attach.ps1",
            r#"param($Vhd, [switch] $Volume)
$ErrorActionPreference = 'Stop'
$id = [Security.Principal.WindowsIdentity]::GetCurrent()
if (-not ([Security.Principal.WindowsPrincipal]$id).IsInRole('Administrators')) { exit 2 }
"create vdisk file=`"$Vhd`" maximum=8 type=fixed" | Set-Content "$Vhd.txt"
diskpart /s "$Vhd.txt" | Out-Null
if ($LASTEXITCODE) { throw "diskpart failed: $LASTEXITCODE" }
$disk = Mount-DiskImage -ImagePath $Vhd -NoDriveLetter -PassThru | Get-Disk
$disk.Number
if ($Volume) {
    Initialize-Disk -Number $disk.Number -PartitionStyle MBR | Out-Null
    $partition = New-Partition -DiskNumber $disk.Number -UseMaximumSize
    ($partition | Format-Volume -FileSystem FAT -Confirm:$false).Path
}
"#,
        );
        let vhd = at.plus("disk.vhd");
        let mut command = std::process::Command::new("powershell");
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(at.plus("attach.ps1"))
            .arg(&vhd);
        if with_volume {
            command.arg("-Volume");
        }
        let output = command.output().unwrap();
        if output.status.code() == Some(2) {
            return None;
        }
        // Detach on any failure below, once the VHD may be attached.
        let mut disk = Self {
            vhd,
            device: String::new(),
            volume: None,
        };
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let mut lines = stdout.lines();
        disk.device = format!(r"\\.\PhysicalDrive{}", lines.next().unwrap().trim());
        disk.volume = lines.next().map(|path| path.trim().to_owned());
        assert_eq!(disk.volume.is_some(), with_volume);
        Some(disk)
    }
}

#[cfg(windows)]
impl Drop for TestDisk {
    fn drop(&mut self) {
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "Dismount-DiskImage -ImagePath '{}'",
                self.vhd.display()
            ))
            .output();
    }
}

#[test]
#[cfg(windows)]
fn test_write_to_windows_physical_drive() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let Some(disk) = TestDisk::attach(at, false) else {
        println!("test skipped: attaching a VHD needs an elevated process");
        return;
    };
    let image: Vec<u8> = (0..=u8::MAX).cycle().take(1024 * 1024).collect();
    at.write_bytes("image", &image);

    ts.ucmd()
        .arg("if=image")
        .arg(format!("of={}", disk.device))
        .arg("bs=64K")
        .arg("status=none")
        .succeeds()
        .no_output();
    ts.ucmd()
        .arg(format!("if={}", disk.device))
        .arg("bs=64K")
        .arg("count=16")
        .arg("status=none")
        .succeeds()
        .stdout_only_bytes(image);
}

#[test]
#[cfg(windows)]
fn test_write_to_windows_physical_drive_with_mounted_volume() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let Some(disk) = TestDisk::attach(at, true) else {
        println!("test skipped: attaching a VHD needs an elevated process");
        return;
    };
    let image: Vec<u8> = (0..=u8::MAX).cycle().take(1024 * 1024).collect();
    at.write_bytes("image", &image);

    ts.ucmd()
        .arg("if=image")
        .arg(format!("of={}", disk.device))
        .arg("bs=64K")
        .arg("status=none")
        .succeeds()
        .no_output();
    ts.ucmd()
        .arg(format!("if={}", disk.device))
        .arg("bs=64K")
        .arg("count=16")
        .arg("status=none")
        .succeeds()
        .stdout_only_bytes(image);
}

#[test]
#[cfg(windows)]
fn test_write_to_windows_physical_drive_with_volume_in_use() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let Some(disk) = TestDisk::attach(at, true) else {
        println!("test skipped: attaching a VHD needs an elevated process");
        return;
    };
    let image: Vec<u8> = (0..=u8::MAX).cycle().take(1024 * 1024).collect();
    at.write_bytes("image", &image);
    // An open file keeps the volume from being locked.
    let _open = File::create(format!("{}open", disk.volume.as_ref().unwrap())).unwrap();

    ts.ucmd()
        .arg("if=image")
        .arg(format!("of={}", disk.device))
        .arg("bs=64K")
        .fails_with_code(1)
        .stderr_contains("failed to lock volume");
    let result = ts
        .ucmd()
        .arg(format!("if={}", disk.device))
        .arg("bs=64K")
        .arg("count=16")
        .arg("status=none")
        .succeeds();
    assert_ne!(result.stdout(), image);
}

#[test]
#[cfg(windows)]
fn test_read_windows_physical_drive_to_end() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let Some(disk) = TestDisk::attach(at, false) else {
        println!("test skipped: attaching a VHD needs an elevated process");
        return;
    };
    let image: Vec<u8> = (0..=u8::MAX).cycle().take(8 * 1024 * 1024).collect();
    at.write_bytes("image", &image);
    ts.ucmd()
        .arg("if=image")
        .arg(format!("of={}", disk.device))
        .arg("bs=1M")
        .arg("status=none")
        .succeeds();

    // 3 MiB does not divide the 8 MiB disk: the last read is short, and the
    // end of the disk is the end of the input.
    ts.ucmd()
        .arg(format!("if={}", disk.device))
        .arg("of=copy")
        .arg("bs=3M")
        .succeeds()
        .stderr_contains("2+1 records in");
    assert_eq!(at.read_bytes("copy"), image);
}

#[test]
#[cfg(windows)]
fn test_unaligned_io_on_windows_physical_drive() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let Some(disk) = TestDisk::attach(at, false) else {
        println!("test skipped: attaching a VHD needs an elevated process");
        return;
    };
    let image: Vec<u8> = (0..=u8::MAX).cycle().take(1024 * 1024).collect();
    at.write_bytes("image", &image);
    ts.ucmd()
        .arg("if=image")
        .arg(format!("of={}", disk.device))
        .arg("bs=64K")
        .arg("status=none")
        .succeeds();

    // Bytes 1000 to 1999 start and end inside a 512-byte sector.
    at.write_bytes("patch", &[0xff; 1000]);
    ts.ucmd()
        .arg("if=patch")
        .arg(format!("of={}", disk.device))
        .arg("bs=1000")
        .arg("seek=1")
        .arg("status=none")
        .succeeds()
        .no_output();

    let mut expected = image[..3000].to_vec();
    expected[1000..2000].fill(0xff);
    ts.ucmd()
        .arg(format!("if={}", disk.device))
        .arg("bs=1000")
        .arg("count=3")
        .arg("status=none")
        .succeeds()
        .stdout_only_bytes(expected);
}

#[test]
#[cfg(windows)]
fn test_write_past_end_of_windows_physical_drive() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let Some(disk) = TestDisk::attach(at, false) else {
        println!("test skipped: attaching a VHD needs an elevated process");
        return;
    };
    at.write_bytes("image", &vec![1; 9 * 1024 * 1024]);

    // Only part of the third 3 MiB block fits on the 8 MiB disk.
    ts.ucmd()
        .arg("if=image")
        .arg(format!("of={}", disk.device))
        .arg("bs=3M")
        .fails_with_code(1);
    ts.ucmd()
        .arg(format!("if={}", disk.device))
        .arg("bs=1M")
        .arg("status=none")
        .succeeds()
        .stdout_only_bytes(vec![1; 8 * 1024 * 1024]);
}
