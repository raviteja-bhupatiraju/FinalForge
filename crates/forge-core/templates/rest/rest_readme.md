# $NAME

A REST API of to-do items (axum + tokio); `src/lib.rs` has the routes.

    cargo run
    cargo test

Then, from another terminal:

    curl http://127.0.0.1:3000/todos
    curl -X POST -H "content-type: application/json" -d "{\"title\": \"Learn axum\"}" http://127.0.0.1:3000/todos
    curl -X PUT -H "content-type: application/json" -d "{\"done\": true}" http://127.0.0.1:3000/todos/1
    curl -X DELETE http://127.0.0.1:3000/todos/1

`ADDR=0.0.0.0:8080 cargo run` serves on another address.
