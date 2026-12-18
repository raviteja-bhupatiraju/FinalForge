# $NAME

A program that loads plugins at run time (libloading), and a plugin,
in one workspace:

- `src/main.rs`: the host; its comment describes the plugin interface
- `plugins/greeter`: a plugin, a `cdylib` with `extern "C"` functions

    cargo build
    cargo run -- Ada

`cargo build` builds the host and the plugins into `target/debug`, where
the host looks for them (`cargo run -- Ada some/folder` looks elsewhere).
Make another plugin: copy plugins/greeter, rename its package, and add
it to `members` and `default-members` in Cargo.toml.
