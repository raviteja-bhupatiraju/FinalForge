# $NAME

A program that runs Rhai scripts.  Scripts call the Rust functions and
use the Rust types the program registers (`engine` in src/main.rs), so
users can change what it does without recompiling it.

    cargo run
    cargo run -- scripts/main.rhai
    cargo test

The Rhai book: https://rhai.rs/book
