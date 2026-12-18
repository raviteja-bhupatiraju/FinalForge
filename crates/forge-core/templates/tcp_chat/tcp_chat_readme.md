# $NAME

A TCP chat server on tokio: every line a client sends reaches the
others.

    cargo run                       (listens on 127.0.0.1:7878)
    cargo run -- 0.0.0.0:9000       (another address)
    cargo test

Connect from two other terminals with `telnet 127.0.0.1 7878` or
`nc 127.0.0.1 7878` and type.  `/name Alice` renames you, `/quit` leaves.
