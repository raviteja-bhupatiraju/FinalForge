# $NAME

A library whose errors are an enum made with thiserror: each variant
carries what the caller needs (line, key, the underlying error) and a
message.  `report` prints an error with its chain of causes.

    cargo test
    cargo run --example load

`examples/load.rs` shows a program's own error type wrapping the
library's with `#[from]`, so `?` converts between them.
