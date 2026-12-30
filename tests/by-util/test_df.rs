// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore udev pcent iuse itotal iused ipcent ifree outpu binfmt Utilisé Monté

#![allow(
    clippy::similar_names,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp
)]

use std::collections::HashSet;

#[cfg(target_os = "linux")]
use rstest::rstest;
#[cfg(not(any(target_os = "freebsd", windows)))]
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::TestScenario;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_df_compatible_no_size_arg() {
    new_ucmd!().arg("-a").succeeds();
}

#[test]
fn test_df_shortened_long_argument() {
    new_ucmd!().arg("--a").succeeds();
}

#[test]
fn test_df_compatible() {
    new_ucmd!().arg("-ah").succeeds();
}

#[test]
fn test_df_compatible_type() {
    new_ucmd!().arg("-aT").succeeds();
}

#[test]
fn test_df_compatible_si() {
    new_ucmd!().arg("-aH").succeeds();
}

#[test]
fn test_df_compatible_sync() {
    new_ucmd!().arg("--sync").succeeds();
}

#[test]
fn test_df_arguments_override_themselves() {
    new_ucmd!().args(&["--help", "--help"]).succeeds();
    new_ucmd!().arg("-aa").succeeds();
    new_ucmd!()
        .args(&["--block-size=3000", "--block-size=1000"])
        .succeeds();
    new_ucmd!().args(&["--total", "--total"]).succeeds();
    new_ucmd!().arg("-hh").succeeds();
    new_ucmd!().arg("-HH").succeeds();
    new_ucmd!().arg("-ii").succeeds();
    new_ucmd!().arg("-kk").succeeds();
    new_ucmd!().arg("-ll").succeeds();
    new_ucmd!().args(&["--no-sync", "--no-sync"]).succeeds();
    new_ucmd!().arg("-PP").succeeds();
    new_ucmd!().args(&["--sync", "--sync"]).succeeds();
    new_ucmd!().arg("-TT").succeeds();
}

#[test]
fn test_df_conflicts_overriding() {
    new_ucmd!().arg("-hH").succeeds();
    new_ucmd!().arg("-Hh").succeeds();
    new_ucmd!().args(&["--no-sync", "--sync"]).succeeds();
    new_ucmd!().args(&["--sync", "--no-sync"]).succeeds();
    new_ucmd!().args(&["-k", "--block-size=3000"]).succeeds();
    new_ucmd!().args(&["--block-size=3000", "-k"]).succeeds();
}

#[test]
fn test_df_output_arg() {
    new_ucmd!().args(&["--output=source", "-iPT"]).fails();
    new_ucmd!().args(&["-iPT", "--output=source"]).fails();
    new_ucmd!()
        .args(&["--output=source", "--output=source"])
        .fails();
}

#[test]
#[cfg(windows)]
fn test_inodes_not_supported_windows() {
    // The notice goes to stdout with exit 0, before any other option is validated.
    for args in [&["-i"][..], &["-i", "--block-size=bogus"][..]] {
        new_ucmd!()
            .args(args)
            .succeeds()
            .stdout_only("df: doesn't support -i option\n");
    }
}

#[test]
fn test_df_output() {
    let expected = vec![
        "Filesystem",
        "Size",
        "Used",
        "Avail",
        "Use%",
        "Mounted",
        "on",
    ];
    let output = new_ucmd!()
        .arg("-H")
        .arg("--total")
        .succeeds()
        .stdout_str_lossy();
    let actual = output.lines().take(1).collect::<Vec<&str>>()[0];
    let actual = actual.split_whitespace().collect::<Vec<_>>();
    assert_eq!(actual, expected);
}

#[test]
fn test_df_follows_symlinks() {
    let output = new_ucmd!()
        .arg("-h")
        .arg("--output=source")
        .succeeds()
        .stdout_str_lossy();

    let filesystems = output.lines().skip(1).collect::<Vec<&str>>();
    assert!(
        filesystems
            .iter()
            .all(|&x| !std::path::Path::new(x).is_symlink())
    );
}

// `at_and_ucmd` is not imported on FreeBSD or Windows.
#[cfg(all(unix, not(target_os = "freebsd")))]
#[test]
fn test_df_operand_is_not_matched_by_a_file_named_like_a_mount_source() {
    // Mount sources such as "tmpfs" are labels. A file of that name in the
    // working directory must not stand in for the operand.
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_dir("/", "tmpfs");

    let output = ucmd
        .arg("--output=target")
        .arg("/")
        .succeeds()
        .stdout_str_lossy();

    assert_eq!(output.lines().nth(1).expect("df printed no row"), "/");
}

#[test]
fn test_df_trailing_zeros() {
    use regex::Regex;

    new_ucmd!()
        .arg("-h")
        .arg("--output=size,used")
        .arg("--total")
        .succeeds()
        .stdout_does_not_match(&Regex::new("\\s[1-9][A-Z]").unwrap());
}

#[test]
fn test_df_rounding() {
    use regex::Regex;

    new_ucmd!()
        .arg("-H")
        .arg("--output=size,used")
        .arg("--total")
        .succeeds()
        .stdout_does_not_match(&Regex::new("\\s\\d{3}\\.\\d[A-Z]").unwrap());
}

#[test]
fn test_df_output_overridden() {
    let expected = vec![
        "Filesystem",
        "Size",
        "Used",
        "Avail",
        "Use%",
        "Mounted",
        "on",
    ];
    let output = new_ucmd!()
        .arg("-hH")
        .arg("--total")
        .succeeds()
        .stdout_str_lossy();
    let actual = output.lines().take(1).collect::<Vec<&str>>()[0];
    let actual = actual.split_whitespace().collect::<Vec<_>>();
    assert_eq!(actual, expected);
}

#[test]
fn test_default_headers() {
    let expected = vec![
        "Filesystem",
        "1K-blocks",
        "Used",
        "Available",
        "Use%",
        "Mounted",
        "on",
    ];
    let output = new_ucmd!().succeeds().stdout_str_lossy();
    let actual = output.lines().take(1).collect::<Vec<&str>>()[0];
    let actual = actual.split_whitespace().collect::<Vec<_>>();
    assert_eq!(actual, expected);
}

#[test]
fn test_precedence_of_human_readable_and_si_header_over_output_header() {
    let args = ["-h", "--human-readable", "-H", "--si"];

    for arg in args {
        let output = new_ucmd!()
            .args(&[arg, "--output=size"])
            .succeeds()
            .stdout_str_lossy();
        let header = output.lines().next().unwrap();
        assert_eq!(header, " Size");
    }
}

#[test]
fn test_used_header_starts_with_space() {
    let output = new_ucmd!()
        // using -h here to ensure the width of the column's content is <= 4
        .args(&["-h", "--output=used"])
        .succeeds()
        .stdout_str_lossy();
    let header = output.lines().next().unwrap();
    assert_eq!(header, " Used");
}

#[test]
#[cfg(not(target_os = "freebsd"))] // FIXME: fix this test for FreeBSD
fn test_total_option_with_single_dash() {
    // These should fail because `-total` should have two dashes,
    // not just one.
    new_ucmd!().arg("-total").fails();
}

/// Test that the order of rows in the table does not change across executions.
#[test]
fn test_order_same() {
    let output1 = new_ucmd!()
        .arg("--output=source")
        .succeeds()
        .stdout_str_lossy();
    let output2 = new_ucmd!()
        .arg("--output=source")
        .succeeds()
        .stdout_str_lossy();
    assert_eq!(output1, output2);
}

/// Test of mount point begin repeated
#[cfg(all(unix, not(target_os = "freebsd")))] // FIXME: fix this test for FreeBSD
#[test]
fn test_output_mp_repeat() {
    let output1 = new_ucmd!().arg("/").arg("/").succeeds().stdout_str_lossy();
    let output1: Vec<String> = output1
        .lines()
        .map(|l| String::from(l.split_once(' ').unwrap().0))
        .collect();
    assert_eq!(3, output1.len());
    assert_eq!(output1[1], output1[2]);
}

#[test]
fn test_output_conflict_options() {
    for option in ["-i", "-T", "-P"] {
        new_ucmd!().arg("--output=source").arg(option).fails();
    }
}

#[test]
fn test_output_option() {
    new_ucmd!().arg("--output").succeeds();
    new_ucmd!().arg("--output=source,target").succeeds();
    new_ucmd!().arg("--output=invalid_option").fails();
}

// `--output-format` also starts with these, so they must stay unambiguous.
#[rstest::rstest]
#[case::o("--o=source")]
#[case::out("--out=source")]
#[case::outpu("--outpu=source")]
fn test_output_option_prefix(#[case] arg: &str) {
    let output = new_ucmd!().arg(arg).succeeds().stdout_str_lossy();
    assert_eq!(output.lines().next().map(str::trim_end), Some("Filesystem"));
}

#[test]
#[cfg(not(target_os = "freebsd"))] // FIXME: fix this test for FreeBSD
fn test_output_option_without_equals_sign() {
    new_ucmd!().arg("--output").arg(".").succeeds();
}

#[test]
fn test_type_option() {
    let fs_types = new_ucmd!()
        .arg("--output=fstype")
        .succeeds()
        .stdout_str_lossy();
    let fs_type = fs_types.lines().nth(1).unwrap().trim();

    new_ucmd!().args(&["-t", fs_type]).succeeds();
    new_ucmd!()
        .args(&["-t", fs_type, "-t", "nonexisting"])
        .succeeds();
    new_ucmd!()
        .args(&["-t", "nonexisting"])
        .fails()
        .stderr_contains("no file systems processed");
}

#[test]
#[cfg(not(any(target_os = "freebsd", target_os = "openbsd", windows)))] // FIXME: fix test for FreeBSD, OpenBSD & Win
#[cfg(not(feature = "selinux"))]
fn test_type_option_with_file() {
    let fs_type = new_ucmd!()
        .args(&["--output=fstype", "."])
        .succeeds()
        .stdout_str_lossy();
    let fs_type = fs_type.lines().nth(1).unwrap().trim();

    new_ucmd!().args(&["-t", fs_type, "."]).succeeds();
    new_ucmd!()
        .args(&["-t", "nonexisting", "."])
        .fails()
        .stderr_contains("no file systems processed");

    // Assume the mount point at /dev has a different filesystem type to the mount point at /
    new_ucmd!()
        .args(&["-t", fs_type, "/dev"])
        .fails()
        .stderr_contains("no file systems processed");

    let fs_types = new_ucmd!()
        .arg("--output=fstype")
        .succeeds()
        .stdout_str_lossy();
    let fs_types: Vec<_> = fs_types
        .lines()
        .skip(1)
        .filter(|t| t.trim() != fs_type && t.trim() != "")
        .collect();

    if !fs_types.is_empty() {
        new_ucmd!()
            .args(&["-t", fs_types[0], "."])
            .fails()
            .stderr_contains("no file systems processed");
    }
}

#[cfg(target_os = "linux")]
#[rstest]
#[case::proc(&["/proc"], "Type\nproc\n")]
#[case::local(&["-l", "/proc"], "Type\nproc\n")]
#[case::type_selected(&["-t", "proc", "/proc"], "Type\nproc\n")]
#[case::total(&["--total", "/proc"], "Type\nproc\n-\n")]
fn test_file_on_pseudo_filesystem(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .arg("--output=fstype")
        .args(args)
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_exclude_type_option() {
    new_ucmd!().args(&["-x", "ext4", "-x", "ext3"]).succeeds();
}

#[test]
#[cfg(target_os = "linux")]
fn test_exclude_type_does_not_split_on_commas() {
    new_ucmd!()
        .args(&["-t", "ext4", "-x", "tmpfs,ext4"])
        .succeeds()
        .stderr_does_not_contain("both selected and excluded");
}

#[test]
fn test_exclude_all_types() {
    let fs_types = new_ucmd!()
        .arg("--output=fstype")
        .succeeds()
        .stdout_str_lossy();
    let fs_types: HashSet<_> = fs_types.lines().skip(1).collect();

    let mut args = Vec::new();

    for fs_type in fs_types {
        args.push("-x");
        args.push(fs_type.trim_end());
    }

    new_ucmd!()
        .args(&args)
        .fails()
        .stderr_contains("no file systems processed");
}

#[test]
fn test_include_exclude_same_type() {
    new_ucmd!()
        .args(&["-t", "ext4", "-x", "ext4"])
        .fails()
        .stderr_is("df: file system type 'ext4' both selected and excluded\n");
    new_ucmd!()
        .args(&["-t", "ext4", "-x", "ext4", "-t", "ext3", "-x", "ext3"])
        .fails()
        .stderr_is(
            "df: file system type 'ext4' both selected and excluded\n\
             df: file system type 'ext3' both selected and excluded\n",
        );
}

#[cfg_attr(
    all(target_arch = "aarch64", target_os = "linux"),
    ignore = "Issue #7158 - Test not supported on ARM64 Linux"
)]
#[test]
fn test_total() {
    // Example output:
    //
    //     Filesystem            1K-blocks     Used Available Use% Mounted on
    //     udev                    3858016        0   3858016   0% /dev
    //     ...
    //     /dev/loop14               63488    63488         0 100% /snap/core20/1361
    //     total                 258775268 98099712 148220200  40% -
    // Use explicit numeric-only columns to avoid whitespace issues in Filesystem or Mounted on columns
    let output = new_ucmd!()
        .arg("--output=size,used,avail")
        .arg("--total")
        .succeeds()
        .stdout_str_lossy();

    // Skip the header line.
    let lines: Vec<&str> = output.lines().skip(1).collect();

    // Parse the values from the last row (report totals)
    let last_line = lines.last().unwrap();
    let mut iter = last_line.split_whitespace();
    let reported_total_size: u64 = iter.next().unwrap().parse().unwrap();
    let reported_total_used: u64 = iter.next().unwrap().parse().unwrap();
    let reported_total_avail: u64 = iter.next().unwrap().parse().unwrap();

    // Loop over each row except the last, computing the sum of each column.
    let mut computed_total_size: u64 = 0;
    let mut computed_total_used: u64 = 0;
    let mut computed_total_avail: u64 = 0;
    let n = lines.len();
    for line in &lines[..n - 1] {
        let mut iter = line.split_whitespace();
        computed_total_size += iter.next().unwrap().parse::<u64>().unwrap();
        computed_total_used += iter.next().unwrap().parse::<u64>().unwrap();
        computed_total_avail += iter.next().unwrap().parse::<u64>().unwrap();
    }

    // The total row is the sum of the raw byte counts rounded up once, like
    // GNU df (9.11) does, while every other row is rounded up on its own. So
    // the sum of the rows can exceed the total by less than one block per row.
    let rows = (n - 1) as u64;
    for (computed, reported) in [
        (computed_total_size, reported_total_size),
        (computed_total_used, reported_total_used),
        (computed_total_avail, reported_total_avail),
    ] {
        assert!(
            reported <= computed && computed - reported < rows.max(1),
            "total {reported} is not the rounded sum of {rows} rows summing to {computed}"
        );
    }
}

#[test]
fn test_total_rounds_up_once() {
    // With a block size larger than the filesystem, each of the two rows
    // rounds up to a single block, but the total is rounded once from the
    // summed bytes, as GNU df (9.11) does, so it is 1 and not 2.
    let output = new_ucmd!()
        .args(&[
            "--total",
            "--output=size",
            "--block-size=10000000000000000000",
            ".",
            ".",
        ])
        .succeeds()
        .stdout_str_lossy();
    let values: Vec<&str> = output.lines().skip(1).map(str::trim).collect();
    assert_eq!(values, vec!["1", "1", "1"]);
}

#[test]
fn test_total_human_readable_with_large_block_size() {
    // Used to multiply the summed rounded-up rows (2 here) back by the block
    // size, which overflowed.
    new_ucmd!()
        .args(&[
            "--total",
            "-h",
            "--block-size=10000000000000000000",
            ".",
            ".",
        ])
        .succeeds();
}

/// Test that the "total" label appears in the correct column.
///
/// The "total" label should appear in the "source" column, or in the
/// "target" column if "source" is not visible.
#[cfg(not(target_os = "freebsd"))] // FIXME: fix this test for FreeBSD
#[test]
fn test_total_label_in_correct_column() {
    let output = new_ucmd!()
        .args(&["--output=source", "--total", "."])
        .succeeds()
        .stdout_str_lossy();
    let last_line = output.lines().last().unwrap();
    assert_eq!(last_line.trim(), "total");

    let output = new_ucmd!()
        .args(&["--output=target", "--total", "."])
        .succeeds()
        .stdout_str_lossy();
    let last_line = output.lines().last().unwrap();
    assert_eq!(last_line.trim(), "total");

    let output = new_ucmd!()
        .args(&["--output=source,target", "--total", "."])
        .succeeds()
        .stdout_str_lossy();
    let last_line = output.lines().last().unwrap();
    assert_eq!(
        last_line.split_whitespace().collect::<Vec<&str>>(),
        vec!["total", "-"]
    );

    let output = new_ucmd!()
        .args(&["--output=target,source", "--total", "."])
        .succeeds()
        .stdout_str_lossy();
    let last_line = output.lines().last().unwrap();
    assert_eq!(
        last_line.split_whitespace().collect::<Vec<&str>>(),
        vec!["-", "total"]
    );
}

#[test]
fn test_use_percentage() {
    let output = new_ucmd!()
        // set block size = 1, otherwise the returned values for
        // "used" and "avail" will be rounded. And using them to calculate
        // the "percentage" values might lead to a mismatch with the returned
        // "percentage" values.
        .args(&["--total", "--output=used,avail,pcent", "--block-size=1"])
        .succeeds()
        .stdout_str_lossy();

    // Skip the header line.
    let lines: Vec<&str> = output.lines().skip(1).collect();

    for line in lines {
        let mut iter = line.split_whitespace();
        let reported_used = iter.next().unwrap().parse::<f64>().unwrap();
        let reported_avail = iter.next().unwrap().parse::<f64>().unwrap();
        let reported_percentage = iter.next().unwrap();
        let reported_percentage = reported_percentage[..reported_percentage.len() - 1]
            .parse::<u8>()
            .unwrap();
        let computed_percentage =
            (100.0 * (reported_used / (reported_used + reported_avail))).ceil() as u8;

        assert_eq!(computed_percentage, reported_percentage);
    }
}

#[test]
fn test_iuse_percentage() {
    let output = new_ucmd!()
        .args(&["--total", "--output=itotal,iused,ipcent"])
        .succeeds()
        .stdout_str_lossy();

    // Skip the header line.
    let lines: Vec<&str> = output.lines().skip(1).collect();

    for line in lines {
        let mut iter = line.split_whitespace();
        let reported_inodes = iter.next().unwrap().parse::<f64>().unwrap();
        let reported_iused = iter.next().unwrap().parse::<f64>().unwrap();
        let reported_percentage = iter.next().unwrap();

        if reported_percentage == "-" {
            assert_eq!(0.0, reported_inodes);
            assert_eq!(0.0, reported_iused);
        } else {
            let reported_percentage = reported_percentage[..reported_percentage.len() - 1]
                .parse::<u8>()
                .unwrap();
            let computed_percentage = (100.0 * (reported_iused / reported_inodes)).ceil() as u8;

            assert_eq!(computed_percentage, reported_percentage);
        }
    }
}

#[test]
fn test_default_block_size() {
    let output = new_ucmd!()
        .arg("--output=size")
        .succeeds()
        .stdout_str_lossy();
    let header = output.lines().next().unwrap().trim().to_string();

    assert_eq!(header, "1K-blocks");

    let output = new_ucmd!()
        .arg("--output=size")
        .env("POSIXLY_CORRECT", "1")
        .succeeds()
        .stdout_str_lossy();
    let header = output.lines().next().unwrap().trim().to_string();

    assert_eq!(header, "512B-blocks");
}

#[test]
fn test_default_block_size_in_posix_portability_mode() {
    fn get_header(s: &str) -> String {
        s.lines()
            .next()
            .unwrap()
            .to_string()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .trim()
            .to_string()
    }

    let output = new_ucmd!().arg("-P").succeeds().stdout_str_lossy();
    assert_eq!(get_header(&output), "1024-blocks");

    let output = new_ucmd!()
        .arg("-P")
        .env("POSIXLY_CORRECT", "1")
        .succeeds()
        .stdout_str_lossy();
    assert_eq!(get_header(&output), "512-blocks");
}

#[test]
#[cfg(unix)]
fn test_posix_portability_has_one_percentage_column() {
    // -P is the six-column POSIX layout with a single percentage column on
    // every platform. Only the shape of the output is checked, not the numbers.
    let output = new_ucmd!().args(&["-P", "/"]).succeeds().stdout_str_lossy();
    let mut lines = output.lines();

    let header: Vec<&str> = lines.next().unwrap().split_whitespace().collect();
    assert_eq!(header.len(), 7, "header: {header:?}");
    assert_eq!(header[4], "Capacity", "header: {header:?}");

    let row: Vec<&str> = lines.next().unwrap().split_whitespace().collect();
    assert_eq!(row.len(), 6, "row: {row:?}");
    assert!(row[4].ends_with('%'), "row: {row:?}");
    assert_eq!(row[5], "/", "row: {row:?}");
}

#[test]
fn test_block_size_1024() {
    fn get_header(block_size: u64) -> String {
        let output = new_ucmd!()
            .args(&["-B", &format!("{block_size}"), "--output=size"])
            .succeeds()
            .stdout_str_lossy();
        output.lines().next().unwrap().trim().to_string()
    }

    assert_eq!(get_header(1024), "1K-blocks");
    assert_eq!(get_header(2048), "2K-blocks");
    assert_eq!(get_header(4096), "4K-blocks");
    assert_eq!(get_header(1024 * 1024), "1M-blocks");
    assert_eq!(get_header(2 * 1024 * 1024), "2M-blocks");
    assert_eq!(get_header(1024 * 1024 * 1024), "1G-blocks");
    assert_eq!(get_header(34 * 1024 * 1024 * 1024), "34G-blocks");

    // multiples of both 1024 and 1000
    assert_eq!(get_header(128_000), "128kB-blocks");
    assert_eq!(get_header(1000 * 1024), "1.1MB-blocks");
    assert_eq!(get_header(1_000_000_000_000), "1TB-blocks");
}

#[test]
fn test_block_size_1m_option_with_output() {
    for args in [["-m", "--output=size"], ["--output=size", "-m"]] {
        let output = new_ucmd!().args(&args).succeeds().stdout_str_lossy();
        let header = output.lines().next().unwrap().trim();

        assert_eq!(header, "1M-blocks");
    }
}

#[rstest::rstest]
#[case("human-readable", "-h")]
#[case("si", "--si")]
fn test_named_block_size(#[case] size: &str, #[case] flag: &str) {
    let scene = TestScenario::new("df");
    let expected = scene
        .ucmd()
        .env("LC_ALL", "C")
        .args(&[flag, "--output=size", "."])
        .succeeds()
        .no_stderr()
        .stdout_str()
        .to_owned();

    scene
        .ucmd()
        .env("LC_ALL", "C")
        .args(&["--block-size", size, "--output=size", "."])
        .succeeds()
        .stdout_only(expected);
}

#[rstest::rstest]
#[case("human-readable", "-h")]
#[case("si", "--si")]
fn test_named_block_size_from_env(
    #[case] size: &str,
    #[case] flag: &str,
    #[values("DF_BLOCK_SIZE", "BLOCK_SIZE", "BLOCKSIZE")] var: &str,
) {
    let scene = TestScenario::new("df");
    let expected = scene
        .ucmd()
        .env("LC_ALL", "C")
        .args(&[flag, "--output=size", "."])
        .succeeds()
        .no_stderr()
        .stdout_str()
        .to_owned();
    let mut command = scene.ucmd();
    for lower_var in ["DF_BLOCK_SIZE", "BLOCK_SIZE", "BLOCKSIZE"]
        .into_iter()
        .skip_while(|name| *name != var)
        .skip(1)
    {
        command.env(lower_var, "2K");
    }
    command
        .env("LC_ALL", "C")
        .env(var, size)
        .args(&["--output=size", "."])
        .succeeds()
        .stdout_only(expected);

    for option in ["-h", "--si", "-k", "-m", "--block-size=2K"] {
        let expected = scene
            .ucmd()
            .env("LC_ALL", "C")
            .args(&[option, "--output=size", "."])
            .succeeds()
            .no_stderr()
            .stdout_str()
            .to_owned();
        scene
            .ucmd()
            .env("LC_ALL", "C")
            .env(var, size)
            .args(&[option, "--output=size", "."])
            .succeeds()
            .stdout_only(expected);
    }
}

#[rstest::rstest]
#[case("human-readable")]
#[case("si")]
fn test_named_block_size_env_precedence(#[case] size: &str) {
    let scene = TestScenario::new("df");
    for (higher_value, option) in [("2K", "-B2K"), ("invalid", "-k"), ("", "-k"), ("0", "-k")] {
        let expected = scene
            .ucmd()
            .env("LC_ALL", "C")
            .args(&[option, "--output=size", "."])
            .succeeds()
            .no_stderr()
            .stdout_str()
            .to_owned();
        scene
            .ucmd()
            .env("LC_ALL", "C")
            .env("DF_BLOCK_SIZE", higher_value)
            .env("BLOCK_SIZE", size)
            .env("BLOCKSIZE", size)
            .args(&["--output=size", "."])
            .succeeds()
            .stdout_only(expected);
    }
}

#[rstest::rstest]
#[case("human-readable", "-h")]
#[case("si", "--si")]
fn test_named_block_size_with_portability(
    #[case] size: &str,
    #[case] flag: &str,
    #[values(false, true)] posixly_correct: bool,
) {
    let scene = TestScenario::new("df");
    let header_and_size = |args: &[&str], env: &[(&str, &str)]| {
        let mut command = scene.ucmd();
        if posixly_correct {
            command.env("POSIXLY_CORRECT", "1");
        }
        for (name, value) in env {
            command.env(name, value);
        }
        let output = command
            .env("LC_ALL", "C")
            .args(args)
            .arg(".")
            .succeeds()
            .no_stderr()
            .stdout_str()
            .to_owned();
        let mut lines = output.lines();
        (
            lines
                .next()
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            lines
                .next()
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap()
                .to_owned(),
        )
    };

    assert_eq!(
        header_and_size(&["-P", "--block-size", size], &[]),
        header_and_size(&["-P", flag], &[]),
    );
    assert_eq!(
        header_and_size(
            &["-P"],
            &[
                ("DF_BLOCK_SIZE", size),
                ("BLOCK_SIZE", size),
                ("BLOCKSIZE", size)
            ],
        ),
        header_and_size(&["-P"], &[]),
    );
}

#[test]
fn test_block_size_with_suffix() {
    fn get_header(block_size: &str) -> String {
        let output = new_ucmd!()
            .args(&["-B", block_size, "--output=size"])
            .succeeds()
            .stdout_str_lossy();
        output.lines().next().unwrap().trim().to_string()
    }

    assert_eq!(get_header("K"), "1K-blocks");
    assert_eq!(get_header("M"), "1M-blocks");
    assert_eq!(get_header("G"), "1G-blocks");
    assert_eq!(get_header("1K"), "1K-blocks");
    assert_eq!(get_header("1M"), "1M-blocks");
    assert_eq!(get_header("1G"), "1G-blocks");
    assert_eq!(get_header("1KiB"), "1K-blocks");
    assert_eq!(get_header("1MiB"), "1M-blocks");
    assert_eq!(get_header("1GiB"), "1G-blocks");
    assert_eq!(get_header("1KB"), "1kB-blocks");
    assert_eq!(get_header("1MB"), "1MB-blocks");
    assert_eq!(get_header("1GB"), "1GB-blocks");
}

#[test]
fn test_df_binary_block_size() {
    fn get_header(block_size: &str) -> String {
        let output = new_ucmd!()
            .args(&["-B", block_size, "--output=size"])
            .succeeds()
            .stdout_str_lossy();
        output.lines().next().unwrap().trim().to_string()
    }

    let test_cases = [
        ("0b1", "1"),
        ("0b10100", "20"),
        ("0b1000000000", "512"),
        ("0b10K", "2K"),
    ];

    for (binary, decimal) in test_cases {
        let binary_result = get_header(binary);
        let decimal_result = get_header(decimal);
        assert_eq!(
            binary_result, decimal_result,
            "Binary {binary} should equal decimal {decimal}"
        );
    }
}

#[test]
fn test_df_binary_env_block_size() {
    fn get_header(env_var: &str, env_value: &str) -> String {
        let output = new_ucmd!()
            .env(env_var, env_value)
            .args(&["--output=size"])
            .succeeds()
            .stdout_str_lossy();
        output.lines().next().unwrap().trim().to_string()
    }

    let binary_header = get_header("DF_BLOCK_SIZE", "0b10000000000");
    let decimal_header = get_header("DF_BLOCK_SIZE", "1024");
    assert_eq!(binary_header, decimal_header);

    let binary_header = get_header("BLOCK_SIZE", "0b10000000000");
    let decimal_header = get_header("BLOCK_SIZE", "1024");
    assert_eq!(binary_header, decimal_header);
}

#[test]
fn test_block_size_in_posix_portability_mode() {
    fn get_header(block_size: &str) -> String {
        let output = new_ucmd!()
            .args(&["-P", "-B", block_size])
            .succeeds()
            .stdout_str_lossy();
        output
            .lines()
            .next()
            .unwrap()
            .to_string()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .trim()
            .to_string()
    }

    assert_eq!(get_header("1024"), "1024-blocks");
    assert_eq!(get_header("1K"), "1024-blocks");
    assert_eq!(get_header("1KB"), "1000-blocks");
    assert_eq!(get_header("1M"), "1048576-blocks");
    assert_eq!(get_header("1MB"), "1000000-blocks");
}

#[test]
fn test_block_size_from_env() {
    fn get_header(env_var: &str, env_value: &str) -> String {
        let output = new_ucmd!()
            .arg("--output=size")
            .env(env_var, env_value)
            .succeeds()
            .stdout_str_lossy();
        output.lines().next().unwrap().trim().to_string()
    }

    assert_eq!(get_header("DF_BLOCK_SIZE", "111"), "111B-blocks");
    assert_eq!(get_header("BLOCK_SIZE", "222"), "222B-blocks");
    assert_eq!(get_header("BLOCKSIZE", "333"), "333B-blocks");
}

#[test]
fn test_block_size_from_env_zero() {
    fn get_header(env_var: &str, env_value: &str) -> String {
        let output = new_ucmd!()
            .arg("--output=size")
            .env(env_var, env_value)
            .succeeds()
            .stdout_str_lossy();
        output.lines().next().unwrap().trim().to_string()
    }

    let default_block_size_header = "1K-blocks";

    assert_eq!(get_header("DF_BLOCK_SIZE", "0"), default_block_size_header);
    assert_eq!(get_header("BLOCK_SIZE", "0"), default_block_size_header);
    assert_eq!(get_header("BLOCKSIZE", "0"), default_block_size_header);
}

#[test]
fn test_block_size_from_env_precedences() {
    fn get_header(one: (&str, &str), two: (&str, &str)) -> String {
        let (k1, v1) = one;
        let (k2, v2) = two;
        let output = new_ucmd!()
            .arg("--output=size")
            .env(k1, v1)
            .env(k2, v2)
            .succeeds()
            .stdout_str_lossy();
        output.lines().next().unwrap().trim().to_string()
    }

    let df_block_size = ("DF_BLOCK_SIZE", "111");
    let block_size = ("BLOCK_SIZE", "222");
    let blocksize = ("BLOCKSIZE", "333");

    assert_eq!(get_header(df_block_size, block_size), "111B-blocks");
    assert_eq!(get_header(df_block_size, blocksize), "111B-blocks");
    assert_eq!(get_header(block_size, blocksize), "222B-blocks");
}

#[test]
fn test_precedence_of_block_size_arg_over_env() {
    let output = new_ucmd!()
        .args(&["-B", "999", "--output=size"])
        .env("DF_BLOCK_SIZE", "111")
        .succeeds()
        .stdout_str_lossy();
    let header = output.lines().next().unwrap().trim().to_string();

    assert_eq!(header, "999B-blocks");
}

#[test]
fn test_invalid_block_size_from_env() {
    let default_block_size_header = "1K-blocks";

    let output = new_ucmd!()
        .arg("--output=size")
        .env("DF_BLOCK_SIZE", "invalid")
        .succeeds()
        .stdout_str_lossy();
    let header = output.lines().next().unwrap().trim().to_string();

    assert_eq!(header, default_block_size_header);

    let output = new_ucmd!()
        .arg("--output=size")
        .env("DF_BLOCK_SIZE", "invalid")
        .env("BLOCK_SIZE", "222")
        .succeeds()
        .stdout_str_lossy();
    let header = output.lines().next().unwrap().trim().to_string();

    assert_eq!(header, default_block_size_header);

    let output = new_ucmd!()
        .arg("--output=size")
        .env("DF_BLOCK_SIZE", "0")
        .env("BLOCK_SIZE", "222")
        .succeeds()
        .stdout_str_lossy();
    let header = output.lines().next().unwrap().trim().to_string();

    assert_eq!(header, default_block_size_header);
}

#[test]
fn test_ignore_block_size_from_env_in_posix_portability_mode() {
    let default_block_size_header = "1024-blocks";

    let output = new_ucmd!()
        .arg("-P")
        .env("DF_BLOCK_SIZE", "111")
        .env("BLOCK_SIZE", "222")
        .env("BLOCKSIZE", "333")
        .succeeds()
        .stdout_str_lossy();
    let header = output
        .lines()
        .next()
        .unwrap()
        .to_string()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .trim()
        .to_string();

    assert_eq!(header, default_block_size_header);
}

#[test]
fn test_too_large_block_size() {
    fn run_command(size: &str) {
        new_ucmd!()
            .arg(format!("--block-size={size}"))
            .fails()
            .stderr_contains(format!("--block-size argument '{size}' too large"));
    }

    let too_large_sizes = vec!["1Y", "1Z"];

    for size in too_large_sizes {
        run_command(size);
    }
}

#[test]
fn test_invalid_block_size() {
    new_ucmd!()
        .arg("--block-size=x")
        .fails()
        .stderr_contains("invalid --block-size argument 'x'");

    new_ucmd!()
        .arg("--block-size=0")
        .fails()
        .stderr_contains("invalid --block-size argument '0'");

    new_ucmd!()
        .arg("--block-size=0K")
        .fails()
        .stderr_contains("invalid --block-size argument '0K'");
}

#[test]
fn test_invalid_block_size_suffix() {
    new_ucmd!()
        .arg("--block-size=1H")
        .fails()
        .stderr_contains("invalid suffix in --block-size argument '1H'");

    new_ucmd!()
        .arg("--block-size=1.2")
        .fails()
        .stderr_contains("invalid suffix in --block-size argument '1.2'");
}

#[test]
fn test_df_invalid_binary_size() {
    new_ucmd!()
        .arg("--block-size=0b123")
        .fails()
        .stderr_contains("invalid suffix in --block-size argument '0b123'");
}

#[test]
fn test_df_binary_edge_cases() {
    new_ucmd!()
        .arg("-B0b")
        .fails()
        .stderr_contains("invalid --block-size argument '0b'");

    new_ucmd!()
        .arg("-B0B")
        .fails()
        .stderr_contains("invalid suffix in --block-size argument '0B'");

    new_ucmd!()
        .arg("--block-size=0b1111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111111")
        .fails()
        .stderr_contains("too large");
}

#[test]
fn test_output_selects_columns() {
    let output = new_ucmd!()
        .args(&["--output=source"])
        .succeeds()
        .stdout_str_lossy();
    assert_eq!(output.lines().next().unwrap(), "Filesystem");

    let output = new_ucmd!()
        .args(&["--output=source,target"])
        .succeeds()
        .stdout_str_lossy();
    assert_eq!(
        output
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>(),
        vec!["Filesystem", "Mounted", "on"]
    );

    let output = new_ucmd!()
        .args(&["--output=source,target,used"])
        .succeeds()
        .stdout_str_lossy();
    assert_eq!(
        output
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>(),
        vec!["Filesystem", "Mounted", "on", "Used"]
    );
}

#[test]
fn test_output_multiple_occurrences() {
    let output = new_ucmd!()
        .args(&["--output=source", "--output=target"])
        .succeeds()
        .stdout_str_lossy();
    assert_eq!(
        output
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>(),
        vec!["Filesystem", "Mounted", "on"]
    );
}

#[test]
fn test_output_file_all_filesystems() {
    // When run with no positional arguments, `df` lets "-" represent
    // the "File" entry for each row.
    let output = new_ucmd!()
        .arg("--output=file")
        .succeeds()
        .stdout_str_lossy();
    let mut lines = output.lines();
    assert_eq!(lines.next().unwrap(), "File");
    for line in lines {
        assert_eq!(line, "-");
    }
}

#[test]
#[cfg(not(any(target_os = "freebsd", windows)))] // FIXME: fix test for FreeBSD & Win
fn test_output_file_specific_files() {
    // Create three files.
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    at.touch("c");

    // When run with positional arguments, the filesystems should
    // appear in the "File" column.
    let output = ucmd
        .args(&["--output=file", "a", "b", "c"])
        .succeeds()
        .stdout_str_lossy();
    let actual: Vec<&str> = output.lines().collect();
    assert_eq!(actual, vec!["File", "a", "b", "c"]);
}

#[test]
#[cfg(not(any(target_os = "freebsd", windows)))]
fn test_output_file_replaces_control_chars() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "a\nb\tc\rd\x1b]0;owned\x07\x7f";
    at.touch(name);
    ucmd.args(&["--output=file", "--", name])
        .succeeds()
        .stdout_only("File\na?b?c?d?]0;owned??\n");
}

#[test]
#[cfg(not(any(target_os = "freebsd", windows)))] // FIXME: fix test for FreeBSD & Win
fn test_file_column_width_if_filename_contains_unicode_chars() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("äöü.txt");

    let output = ucmd
        .args(&["--output=file,target", "äöü.txt"])
        .succeeds()
        .stdout_str_lossy();
    let actual = output.lines().next().unwrap();
    // expected width: 7 chars (length of äöü.txt) + 1 char (column separator)
    assert_eq!(actual, "File    Mounted on");
}

#[test]
fn test_column_width_if_header_contains_unicode_chars() {
    // the French "Used" header "Utilisé" is 7 columns wide but 8 bytes long
    uutests::skip_if_locale_unavailable!("fr_FR.UTF-8");
    let output = new_ucmd!()
        .env("LC_ALL", "fr_FR.UTF-8")
        .args(&["-h", "--output=used,target", "."])
        .succeeds()
        .stdout_str_lossy();
    let actual = output.lines().next().unwrap();
    assert_eq!(actual, "Utilisé Monté sur");
}

#[test]
fn test_output_field_no_more_than_once() {
    new_ucmd!()
        .arg("--output=target,source,target")
        .fails()
        .usage_error("option --output: field 'target' used more than once");
}

#[test]
#[cfg(not(any(target_os = "freebsd", windows)))] // FIXME: fix test for FreeBSD & Win
fn test_nonexistent_file() {
    new_ucmd!()
        .arg("does-not-exist")
        .fails_with_code(1)
        .stderr_only("df: does-not-exist: No such file or directory\n");
    new_ucmd!()
        .args(&["--output=file", "does-not-exist", "."])
        .fails_with_code(1)
        .stderr_is("df: does-not-exist: No such file or directory\n")
        .stdout_is("File\n.\n");
}

#[test]
#[cfg(not(any(target_os = "freebsd", windows)))]
fn test_path_below_a_regular_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    ucmd.arg("file/sub")
        .fails_with_code(1)
        .stderr_only("df: file/sub: Not a directory\n");
}

#[test]
#[cfg(not(any(target_os = "freebsd", windows)))]
fn test_symlink_loop() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.relative_symlink_file("loop", "loop");
    ucmd.arg("loop")
        .fails_with_code(1)
        .stderr_contains("df: loop: ");
}

#[test]
#[cfg(not(any(target_os = "freebsd", windows)))]
fn test_path_in_locked_directory() {
    // Root can search a mode 000 directory, so there is nothing to report.
    if rustix::process::geteuid().is_root() {
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("locked");
    at.set_mode("locked", 0o000);
    let result = ucmd.arg("locked/sub").run();
    // Restore search permission so the fixture directory can be cleaned up.
    at.set_mode("locked", 0o755);
    result
        .code_is(1)
        .stderr_only("df: locked/sub: Permission denied\n");
}

#[test]
#[cfg(target_os = "linux")]
fn test_df_all_shows_binfmt_misc() {
    // Check if binfmt_misc is mounted
    let is_mounted = std::fs::read_to_string("/proc/self/mountinfo")
        .is_ok_and(|content| content.lines().any(|line| line.contains("binfmt_misc")));

    if is_mounted {
        let output = new_ucmd!()
            .args(&["--all", "--output=fstype,target"])
            .succeeds()
            .stdout_str_lossy();

        assert!(
            output.contains("binfmt_misc"),
            "Expected binfmt_misc filesystem to appear in df --all output when it's mounted"
        );
    }
    // If binfmt_misc is not mounted, skip the test silently
}

#[test]
#[cfg(target_os = "linux")]
fn test_df_hides_binfmt_misc_by_default() {
    // Check if binfmt_misc is mounted
    let is_mounted = std::fs::read_to_string("/proc/self/mountinfo")
        .is_ok_and(|content| content.lines().any(|line| line.contains("binfmt_misc")));

    if is_mounted {
        let output = new_ucmd!()
            .args(&["--output=fstype,target"])
            .succeeds()
            .stdout_str_lossy();

        // binfmt_misc should NOT appear in the output without --all
        assert!(
            !output.contains("binfmt_misc"),
            "Expected binfmt_misc filesystem to be hidden in df output without --all"
        );
    }
    // If binfmt_misc is not mounted, skip the test silently
}

/// Run df inside a mount namespace where /proc is masked with tmpfs.
/// Returns (success, stdout, stderr).
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn run_df_with_masked_proc(args: &str) -> Option<(bool, String, String)> {
    use std::process::Command;

    if !uutests::util::unshare_mountable() {
        return None;
    }

    let df_path = TestScenario::new("df").bin_path.clone();
    let output = Command::new("unshare")
        .args(["-rm", "sh", "-c"])
        .arg(format!(
            "mount -t tmpfs tmpfs /proc && {} df {args}",
            df_path.display()
        ))
        .output()
        .ok()?;

    Some((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    ))
}

/// Test df fallback when /proc is masked - should work with path, fail without or with filters.
#[test]
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn test_df_masked_proc_fallback() {
    if let Some((ok, stdout, stderr)) = run_df_with_masked_proc(".") {
        assert!(ok, "df . should succeed: {stderr}");
        assert!(stderr.contains("cannot read table of mounted file systems"));
        assert!(stdout.contains("Filesystem"));
    }

    if let Some((ok, _, _)) = run_df_with_masked_proc("") {
        assert!(!ok, "df without args should fail when /proc is masked");
    }

    for args in ["-a .", "-l .", "-t ext4 .", "-x tmpfs ."] {
        if let Some((ok, _, _)) = run_df_with_masked_proc(args) {
            assert!(!ok, "df {args} should fail when /proc is masked");
        }
    }

    for args in ["-i .", "-T .", "--total ."] {
        if let Some((ok, _, stderr)) = run_df_with_masked_proc(args) {
            assert!(ok, "df {args} should succeed: {stderr}");
        }
    }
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

        assert_eq!(
            result.stderr_as_displayed(),
            "\
df: invalid suffix in --block-size argument '1fb'
   ╭─[ df:1:8 ]
   │
 1 │ df -B 1fb
   │        ─┬
   │         ╰── not a known unit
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
            .arg("--block-size=0")
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert_eq!(result.caret_column(), Some(17));
        assert!(!stderr.contains("not a known unit"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["-B", "1fb"])
            .fails_with_code(1)
            .stderr_is("df: invalid suffix in --block-size argument '1fb'\n");
    }
}

#[test]
fn test_v_flag_ignored() {
    // -v flag is ignored and should succeed
    new_ucmd!().arg("-v").succeeds();
}

#[cfg(feature = "json")]
#[test]
fn test_json() {
    let result = new_ucmd!()
        .args(&["--output-format=json", "--total", "."])
        .succeeds();
    let rows: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    // Sizes are exact byte counts, whatever the block size of the text.
    let table = new_ucmd!().args(&["-B1", "."]).succeeds().stdout_move_str();
    let cells: Vec<&str> = table.lines().nth(1).unwrap().split_whitespace().collect();
    let keys: Vec<&String> = rows[0].as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        [
            "filesystem",
            "size",
            "used",
            "available",
            "use_percent",
            "mounted_on"
        ]
    );
    // `used` and `available` may change between the two runs.
    assert_eq!(rows[0]["filesystem"], cells[0]);
    assert_eq!(rows[0]["size"], cells[1].parse::<u64>().unwrap());
    assert_eq!(rows[0]["mounted_on"], *cells.last().unwrap());
    assert_eq!(rows[1]["filesystem"], "total");
}

#[cfg(feature = "json")]
#[rstest::rstest]
#[case::output(&["--output=file,fstype"], &["file", "type"])]
fn test_json_follows_columns(#[case] args: &[&str], #[case] keys: &[&str]) {
    let result = new_ucmd!()
        .args(&["--output-format=json", "."])
        .args(args)
        .succeeds();
    let value: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    let found: Vec<&String> = value[0].as_object().unwrap().keys().collect();
    assert_eq!(found, keys);
}

#[cfg(feature = "json")]
#[test]
// Windows has no inodes: `-i` only prints a notice.
#[cfg(not(windows))]
fn test_json_inodes() {
    let result = new_ucmd!()
        .args(&["--output-format=json", ".", "-i"])
        .succeeds();
    let value: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    let found: Vec<&String> = value[0].as_object().unwrap().keys().collect();
    assert_eq!(
        found,
        [
            "filesystem",
            "inodes",
            "iused",
            "ifree",
            "iused_percent",
            "mounted_on"
        ]
    );
}

#[cfg(feature = "json")]
#[test]
fn test_json_total_under_target() {
    let result = new_ucmd!()
        .args(&["--output-format=json", "--output=target", "--total", "."])
        .succeeds();
    let rows: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    assert_eq!(rows[1], serde_json::json!({"mounted_on": "total"}));
}

#[cfg(feature = "json")]
#[test]
fn test_json_no_total_when_all_paths_rejected() {
    new_ucmd!()
        .args(&["--output-format=json", "--total", "missing-path"])
        .fails()
        .stdout_is("[]\n");
}

#[rstest::rstest]
#[case::o("--o=target")]
#[case::outpu("--outpu=target")]
fn test_output_prefix_is_not_ambiguous_with_output_format(#[case] arg: &str) {
    new_ucmd!()
        .args(&[arg, "."])
        .succeeds()
        .stdout_str_check(|out| out.starts_with("Mounted on\n"));
}

// `at_and_ucmd` is not imported on FreeBSD or Windows.
#[cfg(all(unix, not(target_os = "freebsd")))]
#[test]
fn test_df_unreadable_directory_and_fifo() {
    use std::os::unix::fs::PermissionsExt;

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("unreadable");
    at.set_mode("unreadable", 0o111);
    at.mkfifo("fifo");

    ucmd.arg("unreadable").succeeds();

    let res = new_ucmd!().current_dir(at.plus("")).arg("fifo").succeeds();
    assert!(!res.stdout_str().is_empty());

    // Restore permissions so the temp directory can be cleaned up cleanly.
    std::fs::set_permissions(
        at.plus("unreadable"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
}
