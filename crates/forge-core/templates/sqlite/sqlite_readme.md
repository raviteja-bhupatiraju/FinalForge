# $NAME

Notes in an SQLite database, with rusqlite.  The `bundled` feature
compiles SQLite into the program: nothing to install.

    cargo run -- add Buy milk
    cargo run -- add Call Ada
    cargo run -- pin 2
    cargo run -- search milk
    cargo run -- list
    cargo test

`src/db.rs` has the SQL.  To change the schema, add a step to
`MIGRATIONS`: existing databases get it the next time they are opened.
