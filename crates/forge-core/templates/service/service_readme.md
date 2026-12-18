# $NAME

A background service: async workers on tokio that log with tracing and
stop cleanly when you press Ctrl+C.

    cargo run
    cargo run -- 5                 (stops by itself after 5 seconds)
    RUST_LOG=debug cargo run       (more logging; Windows: set RUST_LOG=debug)
    cargo test

On Ctrl+C the main task tells every worker to stop (a `watch` channel)
and waits for them to finish what they are doing.
