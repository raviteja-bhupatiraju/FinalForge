# $NAME

A to-do list on the command line: clap subcommands, settings in
`$NAME.toml`, tasks in `tasks.toml`.

    cargo run -- --help
    cargo run -- add Buy milk
    cargo run -- done 1
    cargo run -- list --all
    cargo test

A settings file (`$NAME.toml`, every line optional):

    file = "tasks.toml"
    show_done = false

`tests/cli.rs` runs the built program in a scratch folder and checks
what it prints.
