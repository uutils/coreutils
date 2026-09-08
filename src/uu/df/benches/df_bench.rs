// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use divan::{Bencher, black_box};
use std::ffi::OsString;
use std::io::sink;
use uu_df::{Filesystem, Options, uu_app, write_table};
use uucore::fsext::{FsUsage, MountInfo};

/// Build a fixed mount table so the measure does not depend on the mounts of
/// the machine running the benchmark. Sizes span several orders of magnitude
/// to exercise every human-readable suffix.
fn synthetic_filesystems(count: usize) -> Vec<Filesystem> {
    (0..count)
        .map(|i| {
            let scale = 1u64 << (10 + (i % 5) * 6);
            let blocks = scale + i as u64 * 7919;
            Filesystem {
                file: None,
                mount_info: MountInfo {
                    dev_id: i.to_string(),
                    dev_name: format!("/dev/mapper/vg{}-lv{i}", i % 7),
                    fs_type: ["ext4", "xfs", "btrfs"][i % 3].to_string(),
                    mount_root: OsString::from("/"),
                    mount_dir: OsString::from(format!("/srv/data/volume-{i}")),
                    mount_option: "rw,relatime".to_string(),
                    remote: false,
                    dummy: false,
                },
                usage: FsUsage {
                    blocksize: 4096,
                    blocks,
                    bfree: blocks / 3,
                    bavail: blocks / 4,
                    bavail_top_bit_set: false,
                    files: Some(blocks / 16),
                    ffree: Some(blocks / 40),
                },
            }
        })
        .collect()
}

/// Format the table of a 50000-entry mount table with each output style.
#[divan::bench(args = ["-k", "-h", "-i", "--total", "--output"])]
fn df_write_table(bencher: Bencher, flag: &str) {
    let matches = uu_app().get_matches_from(["df", flag]);
    let options = Options::from_matches(&matches, None).unwrap();
    let filesystems = synthetic_filesystems(50_000);

    bencher
        .with_inputs(|| filesystems.clone())
        .bench_values(|filesystems| black_box(write_table(&mut sink(), filesystems, &options)));
}

fn main() {
    uucore::locale::setup_localization("df").unwrap();
    divan::main();
}
