# $NAME

Data types with serde, read and written as JSON and TOML: renamed
fields, defaults, optional fields, a tagged enum and a field with its own
format.  `project.toml` is a sample.

    cargo test
    cargo run --example convert -- project.toml

The tests read the sample and check that both formats give back what
they were given.
