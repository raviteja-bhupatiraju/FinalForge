# $NAME

An async library on tokio:

- `map_concurrent`: runs work on many items, at most N at a time
- `retry`: tries again with growing waits (exponential backoff)
- `with_timeout`: gives up on work that takes too long

    cargo test

The tests run on tokio's paused clock (`start_paused`), so waiting takes
no real time and the measured times are exact.
