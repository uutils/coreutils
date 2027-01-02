// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! Benchmarks for `ptx`.

use divan::{Bencher, black_box};
use std::ffi::OsStr;
use uu_ptx::uumain;
use uucore::benchmark::{get_bench_args, setup_test_file, text_data};

fn bench_ptx(bencher: Bencher, data: &[u8], args: &[&str]) {
    let file_path = setup_test_file(data);
    let full_args = get_bench_args(args.iter().map(OsStr::new).chain([file_path.as_os_str()]));

    bencher
        .with_inputs(|| full_args.clone().into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

/// Build a fixed ~1 MiB input spread across `num_lines` lines.
fn fixed_size_data(num_lines: usize) -> Vec<u8> {
    let line_len = (1024 * 1024 / num_lines).max(1);
    text_data::generate_by_lines(num_lines, line_len)
}

/// Benchmark the common case of many short lines.
#[divan::bench(args = [100_000])]
fn ptx_short_lines(bencher: Bencher, num_lines: usize) {
    let data = text_data::generate_by_lines(num_lines, 80);
    bench_ptx(bencher, &data, &[]);
}

/// Benchmark Unicode words, including combining marks and non-Latin scripts.
#[divan::bench(args = [10_000])]
fn ptx_non_ascii(bencher: Bencher, num_lines: usize) {
    let lines = [
        "café naïve résumé",
        "Καλημέρα κόσμε",
        "中文 字词",
        "a\u{301} _élan α\u{200c}β",
    ];
    let data = text_data::generate_data_from_words(&lines, num_lines);
    bench_ptx(bencher, &data, &[]);
}

/// Benchmark a fixed ~1 MiB input spread across 100 lines.
#[divan::bench(args = [100])]
fn ptx_long_lines(bencher: Bencher, num_lines: usize) {
    bench_ptx(bencher, &fixed_size_data(num_lines), &[]);
}

/// Benchmark -r on many short lines.
#[divan::bench(args = [100_000])]
fn ptx_input_references_short_lines(bencher: Bencher, num_lines: usize) {
    let data = text_data::generate_by_lines(num_lines, 80);
    bench_ptx(bencher, &data, &["-r"]);
}

/// Benchmark -r on long lines
#[divan::bench(args = [1000])]
fn ptx_input_references_long_lines(bencher: Bencher, num_lines: usize) {
    bench_ptx(bencher, &fixed_size_data(num_lines), &["-r"]);
}

fn tex_special_data(num_lines: usize) -> Vec<u8> {
    let lines = [
        "the permuted index of \\alpha sorted around each keyword",
        "context $x$ lines paired with file_name and A&B output",
        "roughly 50% of {group} entries escaped as #1 or x_1 here",
        "each \\ref and $y$ carries a file_name style suffix too",
        "sorted A&B context around 90% of the {group} keywords",
        "index entries with x_1 and #1 spread across the \\alpha line",
    ];
    text_data::generate_data_from_words(&lines, num_lines)
}

/// Benchmark -T on many short lines.
#[divan::bench(args = [10000])]
fn ptx_tex(bencher: Bencher, num_lines: usize) {
    let data = tex_special_data(num_lines);
    bench_ptx(bencher, &data, &["-T"]);
}

fn main() {
    divan::main();
}
