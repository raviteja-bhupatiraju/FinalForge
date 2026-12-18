//! The benchmarks: `cargo bench` (reports in target/criterion/report).

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use $ID::*;

fn fibonacci(c: &mut Criterion) {
    let mut group = c.benchmark_group("fibonacci");
    for n in [10u32, 20] {
        group.bench_with_input(BenchmarkId::new("recursive", n), &n, |b, &n| b.iter(|| fibonacci_recursive(black_box(n))));
        group.bench_with_input(BenchmarkId::new("iterative", n), &n, |b, &n| b.iter(|| fibonacci_iterative(black_box(n))));
    }
    group.finish();
}

fn search(c: &mut Criterion) {
    let mut group = c.benchmark_group("search");
    for size in [100u64, 10_000] {
        let values: Vec<u64> = (0..size).collect();
        group.bench_with_input(BenchmarkId::new("linear", size), &values, |b, v| b.iter(|| contains_linear(v, black_box(size - 1))));
        group.bench_with_input(BenchmarkId::new("binary", size), &values, |b, v| b.iter(|| contains_sorted(v, black_box(size - 1))));
    }
    group.finish();
}

criterion_group!(benches, fibonacci, search);
criterion_main!(benches);
