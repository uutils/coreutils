// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use divan::{Bencher, black_box};
use tempfile::TempDir;
use uu_dd::uumain;
use uucore::benchmark::{binary_data, get_bench_args};

/// Benchmark basic dd copy with default settings
#[divan::bench]
fn dd_copy_default(bencher: Bencher) {
    let size_mb = 32;
    let temp_dir = TempDir::new().unwrap();
    let input = temp_dir.path().join("input.bin");

    binary_data::create_file(&input, size_mb, b'x');

    let input_str = input.to_str().unwrap();

    bencher
        .with_inputs(|| {
            let output_dir = TempDir::new_in(temp_dir.path()).unwrap();
            let output = output_dir.path().join("output.bin");
            let if_arg = format!("if={input_str}");
            let of_arg = format!("of={}", output.display());
            let args =
                get_bench_args([if_arg.as_str(), of_arg.as_str(), "status=none"]).into_iter();
            (output_dir, args)
        })
        .bench_values(|(output_dir, args)| {
            black_box(uumain(args));
            output_dir
        });
}

/// Benchmark dd copy with 4KB block size (common page size)
#[divan::bench]
fn dd_copy_4k_blocks(bencher: Bencher) {
    let size_mb = 24;
    let temp_dir = TempDir::new().unwrap();
    let input = temp_dir.path().join("input.bin");

    binary_data::create_file(&input, size_mb, b'x');

    let input_str = input.to_str().unwrap();

    bencher
        .with_inputs(|| {
            let output_dir = TempDir::new_in(temp_dir.path()).unwrap();
            let output = output_dir.path().join("output.bin");
            let if_arg = format!("if={input_str}");
            let of_arg = format!("of={}", output.display());
            let args = get_bench_args([if_arg.as_str(), of_arg.as_str(), "bs=4K", "status=none"])
                .into_iter();
            (output_dir, args)
        })
        .bench_values(|(output_dir, args)| {
            black_box(uumain(args));
            output_dir
        });
}

/// Benchmark dd copy with 64KB block size
#[divan::bench]
fn dd_copy_64k_blocks(bencher: Bencher) {
    let size_mb = 64;
    let temp_dir = TempDir::new().unwrap();
    let input = temp_dir.path().join("input.bin");

    binary_data::create_file(&input, size_mb, b'x');

    let input_str = input.to_str().unwrap();

    bencher
        .with_inputs(|| {
            let output_dir = TempDir::new_in(temp_dir.path()).unwrap();
            let output = output_dir.path().join("output.bin");
            let if_arg = format!("if={input_str}");
            let of_arg = format!("of={}", output.display());
            let args = get_bench_args([if_arg.as_str(), of_arg.as_str(), "bs=64K", "status=none"])
                .into_iter();
            (output_dir, args)
        })
        .bench_values(|(output_dir, args)| {
            black_box(uumain(args));
            output_dir
        });
}

/// Benchmark dd copy with 1MB block size
#[divan::bench]
fn dd_copy_1m_blocks(bencher: Bencher) {
    let size_mb = 128;
    let temp_dir = TempDir::new().unwrap();
    let input = temp_dir.path().join("input.bin");

    binary_data::create_file(&input, size_mb, b'x');

    let input_str = input.to_str().unwrap();

    bencher
        .with_inputs(|| {
            let output_dir = TempDir::new_in(temp_dir.path()).unwrap();
            let output = output_dir.path().join("output.bin");
            let if_arg = format!("if={input_str}");
            let of_arg = format!("of={}", output.display());
            let args = get_bench_args([if_arg.as_str(), of_arg.as_str(), "bs=1M", "status=none"])
                .into_iter();
            (output_dir, args)
        })
        .bench_values(|(output_dir, args)| {
            black_box(uumain(args));
            output_dir
        });
}

/// Benchmark dd copy with separate input and output block sizes
#[divan::bench]
fn dd_copy_separate_blocks(bencher: Bencher) {
    let size_mb = 48;
    let temp_dir = TempDir::new().unwrap();
    let input = temp_dir.path().join("input.bin");

    binary_data::create_file(&input, size_mb, b'x');

    let input_str = input.to_str().unwrap();

    bencher
        .with_inputs(|| {
            let output_dir = TempDir::new_in(temp_dir.path()).unwrap();
            let output = output_dir.path().join("output.bin");
            let if_arg = format!("if={input_str}");
            let of_arg = format!("of={}", output.display());
            let args = get_bench_args([
                if_arg.as_str(),
                of_arg.as_str(),
                "ibs=8K",
                "obs=16K",
                "status=none",
            ])
            .into_iter();
            (output_dir, args)
        })
        .bench_values(|(output_dir, args)| {
            black_box(uumain(args));
            output_dir
        });
}

/// Benchmark dd with count limit (partial copy)
#[divan::bench]
fn dd_copy_partial(bencher: Bencher) {
    let size_mb = 32;
    let temp_dir = TempDir::new().unwrap();
    let input = temp_dir.path().join("input.bin");

    binary_data::create_file(&input, size_mb, b'x');

    let input_str = input.to_str().unwrap();

    bencher
        .with_inputs(|| {
            let output_dir = TempDir::new_in(temp_dir.path()).unwrap();
            let output = output_dir.path().join("output.bin");
            let if_arg = format!("if={input_str}");
            let of_arg = format!("of={}", output.display());
            let args = get_bench_args([
                if_arg.as_str(),
                of_arg.as_str(),
                "bs=4K",
                "count=1024",
                "status=none",
            ])
            .into_iter();
            (output_dir, args)
        })
        .bench_values(|(output_dir, args)| {
            black_box(uumain(args));
            output_dir
        });
}

/// Benchmark dd with skip (seeking in input)
#[divan::bench]
fn dd_copy_with_skip(bencher: Bencher) {
    let size_mb = 48;
    let temp_dir = TempDir::new().unwrap();
    let input = temp_dir.path().join("input.bin");

    binary_data::create_file(&input, size_mb, b'x');

    let input_str = input.to_str().unwrap();

    bencher
        .with_inputs(|| {
            let output_dir = TempDir::new_in(temp_dir.path()).unwrap();
            let output = output_dir.path().join("output.bin");
            let if_arg = format!("if={input_str}");
            let of_arg = format!("of={}", output.display());
            let args = get_bench_args([
                if_arg.as_str(),
                of_arg.as_str(),
                "bs=4K",
                "skip=256",
                "status=none",
            ])
            .into_iter();
            (output_dir, args)
        })
        .bench_values(|(output_dir, args)| {
            black_box(uumain(args));
            output_dir
        });
}

/// Benchmark dd skipping 1 GiB and copying 1 MiB from a pipe
#[cfg(unix)]
#[divan::bench(sample_size = 1)]
fn dd_copy_with_stream_skip(bencher: Bencher) {
    use std::io::{Write, pipe};
    use std::os::fd::AsRawFd;

    let input_mib = 1024 + 1;
    let data = &vec![b'x'; 1024 * 1024];

    std::thread::scope(|scope| {
        bencher
            .with_inputs(|| {
                let (reader, mut writer) = pipe().unwrap();
                scope.spawn(move || {
                    for _ in 0..input_mib {
                        writer.write_all(data).unwrap();
                    }
                });
                let if_arg = format!("if=/dev/fd/{}", reader.as_raw_fd());
                let args =
                    get_bench_args([&if_arg, "of=/dev/null", "bs=4K", "skip=256K", "status=none"])
                        .into_iter();
                (reader, args)
            })
            .bench_values(|(reader, args)| {
                assert_eq!(uumain(args), 0);
                reader
            });
    });
}

/// Benchmark dd with seek (seeking in output)
#[divan::bench]
fn dd_copy_with_seek(bencher: Bencher) {
    let size_mb = 48;
    let temp_dir = TempDir::new().unwrap();
    let input = temp_dir.path().join("input.bin");

    binary_data::create_file(&input, size_mb, b'x');

    let input_str = input.to_str().unwrap();

    bencher
        .with_inputs(|| {
            let output_dir = TempDir::new_in(temp_dir.path()).unwrap();
            let output = output_dir.path().join("output.bin");
            let if_arg = format!("if={input_str}");
            let of_arg = format!("of={}", output.display());
            let args = get_bench_args([
                if_arg.as_str(),
                of_arg.as_str(),
                "bs=4K",
                "seek=256",
                "status=none",
            ])
            .into_iter();
            (output_dir, args)
        })
        .bench_values(|(output_dir, args)| {
            black_box(uumain(args));
            output_dir
        });
}

/// Benchmark dd with different block sizes for comparison
#[divan::bench]
fn dd_copy_8k_blocks(bencher: Bencher) {
    let size_mb = 32;
    let temp_dir = TempDir::new().unwrap();
    let input = temp_dir.path().join("input.bin");

    binary_data::create_file(&input, size_mb, b'x');

    let input_str = input.to_str().unwrap();

    bencher
        .with_inputs(|| {
            let output_dir = TempDir::new_in(temp_dir.path()).unwrap();
            let output = output_dir.path().join("output.bin");
            let if_arg = format!("if={input_str}");
            let of_arg = format!("of={}", output.display());
            let args = get_bench_args([if_arg.as_str(), of_arg.as_str(), "bs=8K", "status=none"])
                .into_iter();
            (output_dir, args)
        })
        .bench_values(|(output_dir, args)| {
            black_box(uumain(args));
            output_dir
        });
}

fn main() {
    divan::main();
}
