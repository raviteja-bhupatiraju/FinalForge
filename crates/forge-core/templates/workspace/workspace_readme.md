# $NAME

A Cargo workspace of two crates:

- `crates/core` ($NAME-core): a statistics library, with unit tests and
  a doc test
- `.` ($NAME): the program that uses it, with tests that run it

They share one `Cargo.lock`, one `target/` and the version and edition
in `[workspace.package]`.

    cargo run -- 3 1 4 1 5
    cargo test --workspace
    cargo test -p $NAME-core

Add a crate: `cargo new --lib crates/another`, list it in `members`.
