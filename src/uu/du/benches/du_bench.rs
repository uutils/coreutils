// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use divan::{Bencher, black_box};
use std::ffi::OsStr;
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};
use tempfile::TempDir;
use uu_du::uumain;
use uucore::benchmark::{fs_tree, get_bench_args};

/* too much variance
/// Benchmark default du on balanced tree
#[divan::bench(args = [(5, 4, 10)])]
fn du_balanced_tree(
    bencher: Bencher,
    (depth, dirs_per_level, files_per_dir): (usize, usize, usize),
) {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path();
    fs_tree::create_balanced_tree(temp_path, depth, dirs_per_level, files_per_dir);

    bencher
        .with_inputs(|| get_bench_args([temp_path]))
        .bench_values(|args| black_box(uumain(args)));
}
*/

/* too much variance
/// Benchmark du -a (all files) on balanced tree
#[divan::bench(args = [(4, 3, 10)])]
fn du_all_balanced_tree(
    bencher: Bencher,
    (depth, dirs_per_level, files_per_dir): (usize, usize, usize),
) {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path();
    fs_tree::create_balanced_tree(temp_path, depth, dirs_per_level, files_per_dir);

    bencher
        .with_inputs(|| get_bench_args([OsStr::new("-a"), temp_path.as_os_str()]))
        .bench_values(|args| black_box(uumain(args)));
}
*/

/* too much variance
/// Benchmark du -h (human readable) on balanced tree
#[divan::bench(args = [(5, 4, 10)])]
fn du_human_balanced_tree(
    bencher: Bencher,
    (depth, dirs_per_level, files_per_dir): (usize, usize, usize),
) {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path();
    fs_tree::create_balanced_tree(temp_path, depth, dirs_per_level, files_per_dir);

    bencher
        .with_inputs(|| get_bench_args([OsStr::new("-h"), temp_path.as_os_str()]))
        .bench_values(|args| black_box(uumain(args)));
}
*/

/// Run a throwaway traversal to warm the OS page/inode cache before timing.
fn warm_cache(path: &std::path::Path) {
    let _ = black_box(uumain(get_bench_args([path]).into_iter()));
}

/// Benchmark du on wide directory structures (many files/dirs, shallow).
#[divan::bench(args = [(5000, 500)])]
fn du_wide_tree(bencher: Bencher, (total_files, total_dirs): (usize, usize)) {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path();
    fs_tree::create_wide_tree(temp_path, total_files, total_dirs);
    warm_cache(temp_path);

    bencher
        .with_inputs(|| get_bench_args([temp_path]).into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

/// Benchmark du -a on wide directory structures
#[divan::bench(args = [(5000, 500)])]
fn du_all_wide_tree(bencher: Bencher, (total_files, total_dirs): (usize, usize)) {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path();
    fs_tree::create_wide_tree(temp_path, total_files, total_dirs);
    warm_cache(temp_path);

    bencher
        .with_inputs(|| get_bench_args([OsStr::new("-a"), temp_path.as_os_str()]).into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

/// Benchmark du on deep directory structures
#[divan::bench(args = [(100, 3)])]
fn du_deep_tree(bencher: Bencher, (depth, files_per_level): (usize, usize)) {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path();
    fs_tree::create_deep_tree(temp_path, depth, files_per_level);
    warm_cache(temp_path);

    bencher
        .with_inputs(|| get_bench_args([temp_path]).into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

/// Benchmark du -s (summarize) on balanced tree
#[divan::bench(args = [(5, 4, 10)])]
fn du_summarize_balanced_tree(
    bencher: Bencher,
    (depth, dirs_per_level, files_per_dir): (usize, usize, usize),
) {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path();
    fs_tree::create_balanced_tree(temp_path, depth, dirs_per_level, files_per_dir);
    warm_cache(temp_path);

    bencher
        .with_inputs(|| get_bench_args([OsStr::new("-s"), temp_path.as_os_str()]).into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

/// Benchmark du --dedupe-reflinks on wide tree.
/// Measures the per-file open and identity check added by the flag. Files in
/// `fs_tree` are empty, so FIEMAP itself is skipped here; see
/// `du_dedupe_reflink_clones` for the extent query cost.
#[cfg(target_os = "linux")]
#[divan::bench(args = [(5000, 500)])]
fn du_dedupe_reflinks_wide_tree(bencher: Bencher, (total_files, total_dirs): (usize, usize)) {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path();
    fs_tree::create_wide_tree(temp_path, total_files, total_dirs);

    bencher
        .with_inputs(|| {
            get_bench_args([OsStr::new("--dedupe-reflinks"), temp_path.as_os_str()]).into_iter()
        })
        .bench_values(|args| black_box(uumain(args)));
}

/// Benchmark populated deduplication state using real reflink clones.
///
/// Fixture creation is intentionally outside the timed closure. Filesystems
/// without reflink support do not produce a benchmark sample.
#[cfg(target_os = "linux")]
#[divan::bench]
fn du_dedupe_reflink_clones(bencher: Bencher) {
    const CLONE_COUNT: usize = 256;
    const FILE_SIZE: usize = 1024 * 1024;

    let temp_dir = TempDir::new().unwrap();
    let source = temp_dir.path().join("source");
    let mut data = vec![0_u8; FILE_SIZE];
    let mut random_state = 0x4d59_5df4_d0f3_3173_u64;
    for byte in &mut data {
        random_state ^= random_state << 13;
        random_state ^= random_state >> 7;
        random_state ^= random_state << 17;
        *byte = random_state as u8;
    }
    fs::write(&source, data).unwrap();
    fs::File::open(&source).unwrap().sync_all().unwrap();

    for index in 0..CLONE_COUNT {
        let destination = temp_dir.path().join(format!("clone-{index:04}"));
        let status = Command::new("cp")
            .arg("--reflink=always")
            .arg(&source)
            .arg(destination)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !status.is_ok_and(|status| status.success()) {
            eprintln!("skipping du_dedupe_reflink_clones: reflinks are unsupported");
            return;
        }
    }

    let temp_path = temp_dir.path();
    let args =
        || get_bench_args([OsStr::new("--dedupe-reflinks"), temp_path.as_os_str()]).into_iter();
    if uumain(args()) != 0 {
        eprintln!("skipping du_dedupe_reflink_clones: FIEMAP validation failed");
        return;
    }

    bencher
        .with_inputs(args)
        .bench_values(|args| black_box(uumain(args)));
}

fn main() {
    divan::main();
}
