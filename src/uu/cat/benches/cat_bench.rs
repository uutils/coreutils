use divan::{Bencher, black_box};
use uu_cat::uumain;
use uucore::benchmark::{get_bench_args, setup_test_file};

#[divan::bench(args = [10_000, 10_000_000])]
fn cat_default(bencher: Bencher, size_bytes: usize) {
    let data = vec![b'a'; size_bytes];

    let file_path = setup_test_file(&data);
    let path_str = file_path.to_str().unwrap();
    let args = get_bench_args([&path_str]);

    bencher
        .with_inputs(|| args.clone().into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

#[divan::bench]
fn cat_show_all_short_lines(bencher: Bencher) {
    bench_show_all(bencher, b"a\n");
}

#[divan::bench]
fn cat_show_all_binary(bencher: Bencher) {
    let every_byte: Vec<u8> = (0..=u8::MAX).collect();
    bench_show_all(bencher, &every_byte);
}

fn bench_show_all(bencher: Bencher, pattern: &[u8]) {
    let data = pattern.repeat(10_000_000 / pattern.len());

    let file_path = setup_test_file(&data);
    let path_str = file_path.to_str().unwrap();
    let args = get_bench_args([&"-A", &path_str]);

    bencher
        .with_inputs(|| args.clone().into_iter())
        .bench_values(|args| black_box(uumain(args)));
}

fn main() {
    divan::main();
}
