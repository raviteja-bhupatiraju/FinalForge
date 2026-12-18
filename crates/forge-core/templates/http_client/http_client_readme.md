# $NAME

Calls GitHub's API with reqwest (async, on tokio) and reads the JSON into
Rust structs.

    cargo run
    cargo run -- rust-lang/cargo serde-rs/serde
    cargo test

The requests run at the same time (`tokio::spawn`); the tests read a
sample answer without the network.
