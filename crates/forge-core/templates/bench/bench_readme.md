# $NAME

A library measured with criterion: `benches/compare.rs` times two ways
of computing Fibonacci numbers and of searching a list.

    cargo test
    cargo bench
    cargo bench -- fibonacci       (only those)

criterion runs each function many times, reports the time with its
spread and says whether it changed since the last run.  The HTML report
is `target/criterion/report/index.html`.
