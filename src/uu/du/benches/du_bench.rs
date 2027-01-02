// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use divan::{Bencher, black_box};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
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
fn warm_cache(path: &Path) {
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

/// Benchmark du -H (--dereference-args) with many file operands
#[divan::bench(args = [2000])]
fn du_dereference_args_files(bencher: Bencher, num_files: usize) {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path();
    fs_tree::create_wide_tree(temp_path, num_files, 0);
    warm_cache(temp_path);

    let file_paths: Vec<PathBuf> = (0..num_files)
        .map(|i| temp_path.join(format!("f{i}")))
        .collect();
    let full_args = get_bench_args(
        std::iter::once(OsStr::new("-H")).chain(file_paths.iter().map(|p| p.as_os_str())),
    );

    bencher
        .with_inputs(|| full_args.clone().into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

fn create_dir_with_file(parent: &Path, index: usize) -> PathBuf {
    let dir_path = parent.join(format!("d{index}"));
    fs::create_dir(&dir_path).unwrap();
    File::create(dir_path.join("f0")).unwrap();
    dir_path
}

/// Benchmark du -H --files0-from with many directory operands
#[divan::bench(args = [1500])]
fn du_dereference_args_files0_from(bencher: Bencher, num_dirs: usize) {
    let data_dir = TempDir::new().unwrap();
    let data_path = data_dir.path();
    let list_dir = TempDir::new().unwrap();
    let list_path = list_dir.path().join("files0.txt");

    let mut list_writer = BufWriter::new(File::create(&list_path).unwrap());
    for i in 0..num_dirs {
        let dir_path = create_dir_with_file(data_path, i);
        list_writer
            .write_all(dir_path.as_os_str().as_encoded_bytes())
            .unwrap();
        list_writer.write_all(b"\0").unwrap();
    }
    list_writer.flush().unwrap();
    drop(list_writer);
    warm_cache(data_path);

    let full_args = get_bench_args([
        OsStr::new("-H"),
        OsStr::new("--files0-from"),
        list_path.as_os_str(),
    ]);

    bencher
        .with_inputs(|| full_args.clone().into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

/// Benchmark du -H with many symlink directory operands
#[cfg(unix)]
#[divan::bench(args = [1500])]
fn du_dereference_args_symlinks(bencher: Bencher, num_links: usize) {
    use std::os::unix::fs::symlink;

    let temp_dir = TempDir::new().unwrap();
    let targets_dir = temp_dir.path().join("targets");
    let links_dir = temp_dir.path().join("links");
    fs::create_dir(&targets_dir).unwrap();
    fs::create_dir(&links_dir).unwrap();

    let mut link_paths = Vec::with_capacity(num_links);
    for i in 0..num_links {
        let target = create_dir_with_file(&targets_dir, i);
        let link = links_dir.join(format!("l{i}"));
        symlink(&target, &link).unwrap();
        link_paths.push(link);
    }
    warm_cache(temp_dir.path());

    let full_args = get_bench_args(
        std::iter::once(OsStr::new("-H")).chain(link_paths.iter().map(|p| p.as_os_str())),
    );

    bencher
        .with_inputs(|| full_args.clone().into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

fn main() {
    divan::main();
}
